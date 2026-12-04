//! Wi-Fi between the headset and the Mac: an iroh node at each end, speaking QUIC on the local
//! network with no relay or server beyond it. Each end is known by its key; the Mac serves only
//! the headsets it has paired and advertises itself over mDNS, where the headset finds it. A link
//! is one bidirectional stream carrying the same framed protocol as USB, read and written here as
//! a blocking `Read` and `Write` (docs/ARCHITECTURE.md § Wi-Fi).

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use iroh::address_lookup::UserData;
use iroh::endpoint::{
    BindOpts, ConnectError, ConnectingError, Connection, ConnectionError, Incoming, ReadError,
    RecvStream, SendStream, VarInt, WriteError, presets,
};
use iroh::{Endpoint, EndpointAddr, PublicKey, SecretKey, TransportAddr};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use n0_future::StreamExt;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::mpsc;

/// What both ends speak on a connection.
pub const ALPN: &[u8] = b"openloop/1";
/// The Mac's UDP port, fixed so that a firewall can let headsets in.
pub const PORT: u16 = 47801;
/// Advertised as `<key>._openloop._udp.local`.
const SERVICE: &str = "openloop";
/// The code a Mac closes a connection with when it has not paired the headset's key.
const NOT_PAIRED: u32 = 403;
/// A headset opens its stream with its hello as soon as it connects.
const OPEN_WITHIN: Duration = Duration::from_secs(5);
/// Links waiting for [`Node::accept`].
const WAITING: usize = 4;
/// The longest name advertised; mDNS carries it in a TXT record.
const MAX_NAME: usize = 64;

/// A node's public key: what the other end knows it by.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub [u8; 32]);

impl Key {
    /// Its first eight hex digits.
    pub fn short(&self) -> String {
        self.to_string()[..8].to_owned()
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({})", self.short())
    }
}

impl FromStr for Key {
    type Err = String;

    /// Hex, as [`Key`] prints, or z-base-32.
    fn from_str(text: &str) -> Result<Self, String> {
        PublicKey::from_str(text.trim())
            .map(|key| Key(*key.as_bytes()))
            .map_err(|e| format!("{text:?} is not a key ({e})"))
    }
}

/// The secret key kept in `path`, made the first time and kept readable by its owner alone.
pub fn secret_in(path: &Path) -> io::Result<[u8; 32]> {
    match fs::File::open(path) {
        Ok(mut file) => {
            // A key restored from a backup or copied by hand may have come back readable by
            // others.
            if file.metadata()?.permissions().mode() & 0o077 != 0 {
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            let mut bytes = Vec::with_capacity(32);
            file.read_to_end(&mut bytes)?;
            bytes.try_into().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} does not hold a key", path.display()),
                )
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let secret = SecretKey::generate().to_bytes();
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let partial = path.with_extension("partial");
            // A file left by an earlier attempt keeps its own mode when reopened; only a new one
            // takes 0o600.
            match fs::remove_file(&partial) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&partial)?;
            file.write_all(&secret)?;
            file.sync_all()?;
            fs::rename(&partial, path)?;
            Ok(secret)
        }
        Err(e) => Err(e),
    }
}

/// The public key of `secret`.
pub fn key_of(secret: &[u8; 32]) -> Key {
    Key(*SecretKey::from_bytes(secret).public().as_bytes())
}

/// Decides, for a node that serves, whether the key of a headset that connected may link up. It
/// runs on the node's runtime, so it must not block for long.
pub type Allow = Arc<dyn Fn(Key) -> bool + Send + Sync>;

pub struct Options {
    pub secret: [u8; 32],
    /// The UDP port to listen on, any free one when it is taken; `None` for any.
    pub port: Option<u16>,
    /// Serve the keys this allows (the Mac); `None` serves nobody (the headset).
    pub allow: Option<Allow>,
    /// Advertise over mDNS under this name (the Mac).
    pub advertise: Option<String>,
    /// Look for advertising nodes over mDNS (the headset).
    pub discover: bool,
    /// Listen on loopback alone, so that nothing beyond this computer reaches the node: a
    /// test's.
    pub loopback: bool,
}

/// A Mac seen advertising on the local network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: Key,
    pub name: String,
    pub addresses: Vec<SocketAddr>,
}

type Seen = Arc<Mutex<HashMap<Key, Found>>>;

/// An iroh endpoint and the runtime its tasks run on.
pub struct Node {
    endpoint: Endpoint,
    links: Option<Mutex<mpsc::Receiver<Duplex>>>,
    found: Seen,
    runtime: Runtime,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Node {
    pub fn start(options: Options) -> io::Result<Node> {
        let Options {
            secret,
            port,
            allow,
            advertise,
            discover,
            loopback,
        } = options;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("openloop-wifi")
            .enable_all()
            .build()?;
        let endpoint = runtime.block_on(bind(secret, port, allow.is_some(), loopback))?;
        let found = Seen::default();
        if advertise.is_some() || discover {
            let _entered = runtime.enter();
            let mdns = MdnsAddressLookup::builder()
                .service_name(SERVICE)
                .advertise(advertise.is_some())
                .build(endpoint.id())
                .map_err(io::Error::other)?;
            endpoint
                .address_lookup()
                .map_err(io::Error::other)?
                .add(mdns.clone());
            if let Some(name) = advertise {
                let name: String = name.chars().take(MAX_NAME).collect();
                endpoint.set_user_data_for_address_lookup(UserData::try_from(name).ok());
            }
            if discover {
                runtime.spawn(watch(mdns, found.clone()));
            }
        }
        let links = allow.map(|allow| {
            let (links, waiting) = mpsc::channel(WAITING);
            runtime.spawn(serve(endpoint.clone(), allow, links));
            Mutex::new(waiting)
        });
        Ok(Node {
            endpoint,
            links,
            found,
            runtime,
        })
    }

    pub fn key(&self) -> Key {
        Key(*self.endpoint.id().as_bytes())
    }

    /// The UDP port it listens on.
    pub fn port(&self) -> u16 {
        self.endpoint
            .bound_sockets()
            .first()
            .map_or(0, SocketAddr::port)
    }

    /// Where other nodes on the local network can reach it.
    pub fn addresses(&self) -> Vec<SocketAddr> {
        let mut addresses: Vec<SocketAddr> = self
            .endpoint
            .addr()
            .ip_addrs()
            .copied()
            .filter(|a| reachable(a.ip()))
            .collect();
        addresses.sort();
        addresses
    }

    /// The Macs advertising on the local network now.
    pub fn found(&self) -> Vec<Found> {
        let mut found: Vec<Found> = lock(&self.found).values().cloned().collect();
        found.sort_by(|a, b| (&a.name, a.key).cmp(&(&b.name, b.key)));
        found
    }

    /// Blocks until a headset the node allows links up. Fails at once on a node that serves
    /// nobody.
    pub fn accept(&self) -> io::Result<Duplex> {
        let links = self
            .links
            .as_ref()
            .ok_or_else(|| io::Error::other("this Wi-Fi node serves nobody"))?;
        lock(links)
            .blocking_recv()
            .ok_or_else(|| io::Error::other("the Wi-Fi node stopped"))
    }

    /// Links up with the node of `key`, trying `addresses` and wherever mDNS has seen it. A Mac
    /// that has not paired this node fails it with `PermissionDenied`, now or, when its refusal
    /// comes after the handshake, on the link's first read or write; so does one that unpairs it
    /// later.
    pub fn dial(&self, key: Key, addresses: &[SocketAddr], within: Duration) -> io::Result<Duplex> {
        let id = PublicKey::from_bytes(&key.0).map_err(io::Error::other)?;
        let addr = EndpointAddr::from_parts(id, addresses.iter().copied().map(TransportAddr::Ip));
        let endpoint = self.endpoint.clone();
        self.runtime.block_on(async move {
            let connect = async {
                let connection = endpoint.connect(addr, ALPN).await.map_err(dial_error)?;
                let (send, recv) = connection.open_bi().await.map_err(|e| {
                    if refused(&e) {
                        not_paired()
                    } else {
                        io::Error::new(io::ErrorKind::ConnectionAborted, e)
                    }
                })?;
                Ok(Duplex::new(key, connection, send, recv))
            };
            tokio::time::timeout(within, connect)
                .await
                .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
        })
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let endpoint = self.endpoint.clone();
        self.runtime.block_on(async move {
            let _ = tokio::time::timeout(Duration::from_secs(1), endpoint.close()).await;
        });
    }
}

async fn bind(
    secret: [u8; 32],
    port: Option<u16>,
    serving: bool,
    loopback: bool,
) -> io::Result<Endpoint> {
    let (v4, v6) = if loopback {
        (Ipv4Addr::LOCALHOST, Ipv6Addr::LOCALHOST)
    } else {
        (Ipv4Addr::UNSPECIFIED, Ipv6Addr::UNSPECIFIED)
    };
    let builder = |port: u16| {
        Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&secret))
            .alpns(if serving {
                vec![ALPN.to_vec()]
            } else {
                Vec::new()
            })
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((v4, port)))
            .and_then(|b| {
                b.bind_addr_with_opts(
                    SocketAddr::from((v6, port)),
                    BindOpts::default().set_is_required(false),
                )
            })
            .map_err(io::Error::other)
    };
    if let Some(port) = port.filter(|&p| p != 0)
        && let Ok(endpoint) = builder(port)?.bind().await
    {
        return Ok(endpoint);
    }
    builder(0)?.bind().await.map_err(io::Error::other)
}

fn reachable(ip: IpAddr) -> bool {
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local())
}

async fn serve(endpoint: Endpoint, allow: Allow, links: mpsc::Sender<Duplex>) {
    while let Some(incoming) = endpoint.accept().await {
        let (allow, links) = (allow.clone(), links.clone());
        tokio::spawn(async move {
            if let Some(duplex) = welcome(incoming, &allow).await {
                let _ = links.send(duplex).await;
            }
        });
    }
}

async fn welcome(incoming: Incoming, allow: &Allow) -> Option<Duplex> {
    let connection = incoming.await.ok()?;
    let key = Key(*connection.remote_id().as_bytes());
    if !allow(key) {
        connection.close(VarInt::from_u32(NOT_PAIRED), b"not paired");
        return None;
    }
    let (send, recv) = tokio::time::timeout(OPEN_WITHIN, connection.accept_bi())
        .await
        .ok()?
        .ok()?;
    Some(Duplex::new(key, connection, send, recv))
}

async fn watch(mdns: MdnsAddressLookup, found: Seen) {
    let mut events = mdns.subscribe().await;
    while let Some(event) = events.next().await {
        match event {
            DiscoveryEvent::Discovered { endpoint_info, .. } => {
                let key = Key(*endpoint_info.endpoint_id.as_bytes());
                let seen = Found {
                    key,
                    name: endpoint_info
                        .user_data()
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                    addresses: endpoint_info.ip_addrs().copied().collect(),
                };
                lock(&found).insert(key, seen);
            }
            DiscoveryEvent::Expired { endpoint_id } => {
                lock(&found).remove(&Key(*endpoint_id.as_bytes()));
            }
            _ => {}
        }
    }
}

fn refused(error: &ConnectionError) -> bool {
    matches!(error, ConnectionError::ApplicationClosed(close)
        if close.error_code == VarInt::from_u32(NOT_PAIRED))
}

fn not_paired() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the Mac has not paired this headset",
    )
}

fn dial_error(error: ConnectError) -> io::Error {
    match &error {
        ConnectError::Connection { source, .. }
        | ConnectError::Connecting {
            source: ConnectingError::ConnectionError { source, .. },
            ..
        } if refused(source) => not_paired(),
        _ => io::Error::new(io::ErrorKind::ConnectionRefused, error),
    }
}

/// One link: a bidirectional stream and the connection it runs on.
pub struct Duplex {
    /// The other end.
    pub key: Key,
    pub reader: Reader,
    pub writer: Writer,
    pub closer: Closer,
}

impl Duplex {
    /// Runs on the node's runtime.
    fn new(key: Key, connection: Connection, send: SendStream, recv: RecvStream) -> Self {
        let handle = Handle::current();
        Self {
            key,
            reader: Reader {
                recv,
                handle: handle.clone(),
                timeout: None,
            },
            writer: Writer {
                send,
                handle,
                timeout: None,
            },
            closer: Closer(connection),
        }
    }
}

/// Waits for `work` at most `timeout`, then fails with `TimedOut`, as a socket with a timeout set
/// does.
async fn within<T>(
    timeout: Option<Duration>,
    work: impl Future<Output = io::Result<T>>,
) -> io::Result<T> {
    match timeout {
        Some(limit) => tokio::time::timeout(limit, work)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())),
        None => work.await,
    }
}

/// The stream's receiving half. Reads block the calling thread, which must not be one of the
/// node's runtime.
pub struct Reader {
    recv: RecvStream,
    handle: Handle,
    timeout: Option<Duration>,
}

impl Reader {
    pub fn set_timeout(&mut self, timeout: Option<Duration>) {
        self.timeout = timeout;
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Self {
            recv,
            handle,
            timeout,
        } = self;
        handle.block_on(within(*timeout, async {
            match recv.read(buf).await {
                Ok(n) => Ok(n.unwrap_or(0)),
                Err(ReadError::ConnectionLost(e)) if refused(&e) => Err(not_paired()),
                Err(e) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, e)),
            }
        }))
    }
}

/// The stream's sending half; QUIC sends what it is given at once, so `flush` has nothing to do.
/// Writes block the calling thread, which must not be one of the node's runtime.
pub struct Writer {
    send: SendStream,
    handle: Handle,
    timeout: Option<Duration>,
}

impl Writer {
    pub fn set_timeout(&mut self, timeout: Option<Duration>) {
        self.timeout = timeout;
    }
}

impl Write for Writer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Self {
            send,
            handle,
            timeout,
        } = self;
        handle.block_on(within(*timeout, async {
            send.write(buf).await.map_err(|e| match e {
                WriteError::ConnectionLost(e) if refused(&e) => not_paired(),
                e => io::Error::new(io::ErrorKind::BrokenPipe, e),
            })
        }))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Ends the connection from any thread, so that reads and writes on it fail at once.
#[derive(Clone)]
pub struct Closer(Connection);

impl Closer {
    pub fn close(&self) {
        self.0.close(VarInt::from_u32(0), b"");
    }

    /// Ends the connection as one with a node this one has stopped serving: the other end's
    /// [`Closer::refused`] is then true.
    pub fn refuse(&self) {
        self.0.close(VarInt::from_u32(NOT_PAIRED), b"not paired");
    }

    /// Whether either end has ended the connection.
    pub fn closed(&self) -> bool {
        self.0.close_reason().is_some()
    }

    /// The other end ended the connection because it has not paired this node.
    pub fn refused(&self) -> bool {
        self.0.close_reason().is_some_and(|e| refused(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    fn node(allow: Option<Allow>) -> Node {
        Node::start(Options {
            secret: SecretKey::generate().to_bytes(),
            port: None,
            allow,
            advertise: None,
            discover: false,
            loopback: true,
        })
        .unwrap()
    }

    fn on_loopback(node: &Node) -> [SocketAddr; 1] {
        [SocketAddr::from((Ipv4Addr::LOCALHOST, node.port()))]
    }

    #[test]
    fn a_loopback_node_listens_on_loopback_alone() {
        let bound = node(None).endpoint.bound_sockets();
        assert!(!bound.is_empty(), "bound nowhere");
        assert!(bound.iter().all(|a| a.ip().is_loopback()), "{bound:?}");
    }

    #[test]
    fn a_paired_headset_links_up_and_each_end_reads_what_the_other_wrote() {
        let headset = node(None);
        let paired = headset.key();
        let mac = node(Some(Arc::new(move |key| key == paired)));
        let mut link = headset.dial(mac.key(), &on_loopback(&mac), WAIT).unwrap();
        link.writer.write_all(b"hello").unwrap();
        let mut served = mac.accept().unwrap();
        assert_eq!(served.key, headset.key());
        let mut hello = [0; 5];
        served.reader.read_exact(&mut hello).unwrap();
        assert_eq!(&hello, b"hello");
        served.writer.write_all(&[7; 300_000]).unwrap();
        let mut back = vec![0; 300_000];
        link.reader.read_exact(&mut back).unwrap();
        assert!(back.iter().all(|&b| b == 7));

        served.closer.close();
        link.reader.set_timeout(Some(WAIT));
        let mut more = [0; 1];
        assert!(!matches!(link.reader.read(&mut more), Ok(n) if n > 0));
        assert!(!link.closer.refused(), "closed, not refused");
    }

    #[test]
    fn a_headset_the_mac_has_not_paired_is_told_so() {
        let headset = node(None);
        let mac = node(Some(Arc::new(|_| false)));
        let mut link = match headset.dial(mac.key(), &on_loopback(&mac), WAIT) {
            Ok(link) => link,
            Err(e) => return assert_eq!(e.kind(), io::ErrorKind::PermissionDenied),
        };
        let _ = link.writer.write_all(b"hello");
        link.reader.set_timeout(Some(WAIT));
        let mut buf = [0; 1];
        let read = link.reader.read(&mut buf);
        assert!(
            matches!(&read, Err(e) if e.kind() == io::ErrorKind::PermissionDenied),
            "{read:?}"
        );
        assert!(link.closer.refused());
    }

    #[test]
    fn a_read_gives_up_once_the_other_end_has_been_silent_too_long() {
        let headset = node(None);
        let mac = node(Some(Arc::new(|_| true)));
        let mut link = headset.dial(mac.key(), &on_loopback(&mac), WAIT).unwrap();
        link.writer.write_all(b"hi").unwrap();
        let _served = mac.accept().unwrap();
        link.reader.set_timeout(Some(Duration::from_millis(200)));
        let mut buf = [0; 1];
        let e = link.reader.read(&mut buf).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn the_secret_is_made_once_and_readable_by_its_owner_alone() {
        let dir = std::env::temp_dir().join(format!("openloop-wifi-{}", std::process::id()));
        let path = dir.join("key");
        let first = secret_in(&path).unwrap();
        assert_eq!(secret_in(&path).unwrap(), first);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        fs::remove_dir_all(&dir).unwrap();
        assert_ne!(key_of(&first), key_of(&SecretKey::generate().to_bytes()));
    }

    #[test]
    fn a_secret_left_readable_by_others_is_closed_to_them() {
        let dir = std::env::temp_dir().join(format!("openloop-wifi-loose-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        let secret = SecretKey::generate().to_bytes();
        fs::write(&path, secret).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let partial = path.with_extension("partial");
        fs::write(&partial, b"stale").unwrap();
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o644)).unwrap();

        assert_eq!(secret_in(&path).unwrap(), secret);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        fs::remove_file(&path).unwrap();
        secret_in(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "made anew, not over the stale partial file"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_key_prints_as_hex_and_parses_back() {
        let key = key_of(&SecretKey::generate().to_bytes());
        let text = key.to_string();
        assert_eq!(text.len(), 64);
        assert_eq!(text.parse::<Key>(), Ok(key));
        assert_eq!(key.short(), text[..8]);
        assert!("not a key".parse::<Key>().is_err());
    }
}
