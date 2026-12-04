//! USB networking on the headset: asks Android for the USB network (Meta's USB networking for
//! Horizon OS, `ConnectivityManager.requestNetwork` with `TRANSPORT_USB`), finds the Mac on it
//! and dials it. Everything here runs on its own thread or the net thread's reconnect branch,
//! never on the render thread (docs/ARCHITECTURE.md § Transports).

use std::ffi::{CStr, CString};
use std::io;
use std::mem::size_of;
use std::net::{Ipv6Addr, SocketAddrV6, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use jni::objects::{Global, JObject, JObjectArray, JString};
use jni::{Env, JValue, JavaVM, jni_sig, jni_str};
use openloop_protocol::USB_PORT;

use crate::route::{
    Action, Current, Foreground, LinkChoice, Peer, Requester, Route, Seen, Steadiness,
    echo_request, is_echo_reply, is_mac,
};

/// android.net.NetworkCapabilities constants.
const TRANSPORT_USB: i32 = 8;
const NET_CAPABILITY_INTERNET: i32 = 12;
const NET_CAPABILITY_TRUSTED: i32 = 14;

/// How often the request and the network are looked at.
const POLL: Duration = Duration::from_secs(1);
/// How long the Mac has to answer a probe; it is one USB hop away.
const PROBE_WAIT: Duration = Duration::from_millis(300);
/// How often the Mac is looked for again while the network is up but not carrying the link.
const REPROBE: Duration = Duration::from_secs(5);
/// A Mac on the other end of a USB cable accepts in well under this.
const DIAL_TIMEOUT: Duration = Duration::from_secs(1);
/// Below this the link is USB 2 (Meta reports 480,000 kbps there and 5,120,000 on USB 3).
const USB3_KBPS: i32 = 1_000_000;

/// The USB network as Android reports it.
#[derive(Clone, Debug)]
struct UsbNetwork {
    handle: u64,
    scope_id: u32,
    interface: String,
    downstream_kbps: i32,
}

impl UsbNetwork {
    /// The same network, whatever its reported bandwidth.
    fn same(&self, other: &Self) -> bool {
        (self.handle, self.scope_id, &self.interface)
            == (other.handle, other.scope_id, &other.interface)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the USB-network thread shares with the net thread.
#[derive(Default)]
pub struct Shared {
    /// The Mac, once found on the USB network.
    peer: Mutex<Option<Peer>>,
    /// A link this thread dialled to move the link off adb, for the net thread to serve next.
    ready: Mutex<Option<(TcpStream, Peer)>>,
    /// Kept by the net thread.
    steadiness: Mutex<Steadiness>,
    /// The route of the link up now; the net thread keeps it.
    pub current: Current,
    stop: AtomicBool,
}

impl Shared {
    pub fn peer(&self) -> Option<Peer> {
        *lock(&self.peer)
    }

    pub fn take_ready(&self) -> Option<(TcpStream, Peer)> {
        lock(&self.ready).take()
    }

    pub fn has_ready(&self) -> bool {
        lock(&self.ready).is_some()
    }

    /// Whether links over `peer` keep dying, so it is left to adb.
    pub fn shaky(&self, peer: &Peer) -> bool {
        lock(&self.steadiness).shaky(peer)
    }

    /// Records how long a link over `peer` lasted.
    pub fn ended(&self, peer: Peer, lasted: Duration) {
        if lock(&self.steadiness).ended(peer, lasted) {
            log::warn!(
                "links over USB networking keep ending within {} s; staying on adb until the USB \
                 network changes",
                crate::route::STEADY.as_secs()
            );
        }
    }
}

/// The USB-network thread. Dropping it gives the request back.
pub struct UsbNet {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl UsbNet {
    /// `kick` shuts the link if it runs over adb or Wi-Fi.
    pub fn start(
        choice: LinkChoice,
        foreground: Arc<Foreground>,
        kick: Box<dyn Fn() + Send>,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let thread = choice
            .allows(Route::UsbNetwork)
            .then(|| {
                let shared = shared.clone();
                thread::Builder::new()
                    .name("openloop-usbnet".into())
                    .spawn(move || run(&shared, choice, &foreground, &*kick))
                    .map_err(|e| log::error!("cannot start USB networking: {e}"))
                    .ok()
            })
            .flatten();
        Self { shared, thread }
    }

    pub fn shared(&self) -> Arc<Shared> {
        self.shared.clone()
    }
}

impl Drop for UsbNet {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared, choice: LinkChoice, foreground: &Foreground, kick: &dyn Fn()) {
    let mut requester = Requester::new(choice);
    let mut request: Option<UsbRequest> = None;
    let mut network: Option<UsbNetwork> = None;
    let mut refused: Option<Peer> = None;
    let mut next_probe = Instant::now();
    let mut sequence: u16 = 0;
    let mut unanswered = false;
    let mut polling_failed = false;
    while !shared.stop.load(Ordering::Acquire) {
        let now = Instant::now();
        let seen = Seen {
            focused: foreground.focused(),
            epoch: foreground.epoch(),
            network_up: network.is_some(),
            linked: shared.current.get().is_some(),
            now,
        };
        let action = requester.step(seen);
        if action == Action::Renew {
            log::info!(
                "no USB network came of the last request, which a refused dialog ends; asking again"
            );
            if let Some(held) = request.take() {
                held.release();
            }
        }
        match action {
            Action::Request | Action::Renew => match UsbRequest::request() {
                Ok(made) => {
                    log::info!("asked for USB networking");
                    request = Some(made);
                }
                Err(e) => {
                    log::warn!("cannot ask for USB networking: {e}");
                    requester.failed();
                }
            },
            Action::Release => {
                log::info!(
                    "no USB network and no link for {} s; asking again when the app is next opened",
                    crate::route::GIVE_UP.as_secs()
                );
                if let Some(held) = request.take() {
                    held.release();
                }
            }
            Action::Idle => {}
        }

        let found = if request.is_some() {
            // A failed look changes nothing, so a passing JNI error does not drop the Mac.
            usb_network().unwrap_or_else(|e| {
                if !polling_failed {
                    log::warn!("cannot read the USB network's state: {e}");
                    polling_failed = true;
                }
                network.clone()
            })
        } else {
            None
        };
        let changed = match (&found, &network) {
            (Some(a), Some(b)) => !a.same(b),
            (a, b) => a.is_some() != b.is_some(),
        };
        if changed {
            match &found {
                Some(net) => {
                    log::info!(
                        "USB network up on {}, {} kbps",
                        net.interface,
                        net.downstream_kbps
                    );
                    if net.downstream_kbps < USB3_KBPS {
                        log::info!("USB 2 link: about 300 Mbit/s");
                    }
                }
                None => log::info!("USB network gone"),
            }
            *lock(&shared.peer) = None;
            *lock(&shared.ready) = None;
            next_probe = now;
            unanswered = false;
        }
        network = found;

        if let Some(net) = &network
            && shared.current.get() != Some(Route::UsbNetwork)
            && now >= next_probe
        {
            next_probe = now + REPROBE;
            sequence = sequence.wrapping_add(1);
            let started = Instant::now();
            match find_mac(net, sequence) {
                Ok(ip) => {
                    let peer = Peer {
                        handle: net.handle,
                        mac: SocketAddrV6::new(ip, USB_PORT, 0, net.scope_id),
                    };
                    let mut slot = lock(&shared.peer);
                    if *slot != Some(peer) {
                        log::info!(
                            "found the Mac at {ip}%{} in {} ms",
                            net.interface,
                            started.elapsed().as_millis()
                        );
                    }
                    *slot = Some(peer);
                    drop(slot);
                    unanswered = false;
                    if let Some(from @ (Route::Adb | Route::Wifi)) = shared.current.get()
                        && !shared.shaky(&peer)
                    {
                        move_onto_usb(shared, peer, from, &mut refused, kick);
                    }
                }
                Err(e) => {
                    if !unanswered {
                        log::warn!("no answer from the Mac on {} ({e})", net.interface);
                        unanswered = true;
                    }
                }
            }
        }
        thread::park_timeout(POLL);
    }
    if let Some(held) = request.take() {
        held.release();
    }
}

/// Moves a link over adb or Wi-Fi onto USB networking: dials the Mac there and, once it answers,
/// hands the stream to the net thread and shuts the old link. Dialling first leaves the old link
/// alone when nothing on the Mac listens on the USB network (`openloopd --no-ncm`, the
/// in-process runtime, or a listener not yet bound), and is retried at each probe; on the Mac the
/// new link replaces the old one as soon as it is accepted.
fn move_onto_usb(
    shared: &Shared,
    peer: Peer,
    from: Route,
    refused: &mut Option<Peer>,
    kick: &dyn Fn(),
) {
    if shared.has_ready() {
        return;
    }
    match dial(&peer) {
        Ok(stream) => {
            *refused = None;
            *lock(&shared.ready) = Some((stream, peer));
            kick();
            log::info!("moving the link from {from} to USB networking");
        }
        Err(e) => {
            if *refused != Some(peer) {
                log::info!(
                    "the Mac does not take links over USB networking yet ({e}); staying on {from}"
                );
                *refused = Some(peer);
            }
        }
    }
}

static UNBOUND_TOLD: AtomicBool = AtomicBool::new(false);

/// Binds `fd` to the network `handle`, as `Network.bindSocket` does. Failing that, the socket's
/// scoped link-local address still picks the interface, so it is used unbound.
fn bind_to(handle: u64, fd: RawFd) {
    // SAFETY: plain syscall wrapper on an fd the caller owns.
    if unsafe { ndk_sys::android_setsocknetwork(handle, fd) } != 0 {
        let e = io::Error::last_os_error();
        if !UNBOUND_TOLD.swap(true, Ordering::AcqRel) {
            log::warn!("cannot bind sockets to the USB network ({e}); using them unbound");
        }
    }
}

fn sockaddr(ip: Ipv6Addr, port: u16, scope_id: u32) -> libc::sockaddr_in6 {
    libc::sockaddr_in6 {
        sin6_family: libc::AF_INET6 as libc::sa_family_t,
        sin6_port: port.to_be(),
        sin6_flowinfo: 0,
        sin6_addr: libc::in6_addr {
            s6_addr: ip.octets(),
        },
        sin6_scope_id: scope_id,
    }
}

fn set_option<T>(fd: RawFd, level: libc::c_int, name: libc::c_int, value: &T) -> io::Result<()> {
    // SAFETY: `value` is a valid T of the stated length for the duration of the call.
    let r = unsafe {
        libc::setsockopt(
            fd,
            level,
            name,
            (value as *const T).cast(),
            size_of::<T>() as libc::socklen_t,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The headset's own IPv6 addresses on `interface`.
fn own_addresses(interface: &str) -> Vec<Ipv6Addr> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: a valid out pointer; the list is freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return out;
    }
    let mut at = list;
    while !at.is_null() {
        // SAFETY: getifaddrs returns a valid linked list until freeifaddrs.
        let entry = unsafe { &*at };
        at = entry.ifa_next;
        if entry.ifa_addr.is_null() || entry.ifa_name.is_null() {
            continue;
        }
        // SAFETY: a valid sockaddr and a NUL-terminated name.
        let (family, name) =
            unsafe { ((*entry.ifa_addr).sa_family, CStr::from_ptr(entry.ifa_name)) };
        if i32::from(family) == libc::AF_INET6 && name.to_bytes() == interface.as_bytes() {
            // SAFETY: an AF_INET6 sockaddr is a sockaddr_in6.
            let addr = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_in6>() };
            out.push(Ipv6Addr::from(addr.sin6_addr.s6_addr));
        }
    }
    // SAFETY: the list getifaddrs returned, freed once.
    unsafe { libc::freeifaddrs(list) };
    out
}

/// Finds the Mac on the USB network: an echo request to the link's all-nodes group, which only
/// the Mac's kernel can answer on a point-to-point link. `openloopd` sends nothing itself, so it
/// needs no Local Network permission on the Mac.
fn find_mac(net: &UsbNetwork, sequence: u16) -> io::Result<Ipv6Addr> {
    // An unprivileged ICMP "ping" socket, which Android opens to every app.
    // SAFETY: plain socket(2); OwnedFd closes it.
    let raw = unsafe {
        libc::socket(
            libc::AF_INET6,
            libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
            libc::IPPROTO_ICMPV6,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh descriptor nobody else owns.
    let socket = unsafe { OwnedFd::from_raw_fd(raw) };
    let fd = socket.as_raw_fd();
    bind_to(net.handle, fd);
    let scope = net.scope_id as libc::c_int;
    let off: libc::c_int = 0;
    // The destination's scope already picks the interface; these only tighten it.
    let _ = set_option(fd, libc::IPPROTO_IPV6, libc::IPV6_MULTICAST_IF, &scope);
    let _ = set_option(fd, libc::IPPROTO_IPV6, libc::IPV6_MULTICAST_LOOP, &off);
    let slice = libc::timeval {
        tv_sec: 0,
        tv_usec: 100_000,
    };
    set_option(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, &slice)?;

    let probe = echo_request(sequence);
    let all_nodes = sockaddr(Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1), 0, net.scope_id);
    // SAFETY: valid buffers of the stated lengths.
    let sent = unsafe {
        libc::sendto(
            fd,
            probe.as_ptr().cast(),
            probe.len(),
            0,
            (&all_nodes as *const libc::sockaddr_in6).cast(),
            size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        )
    };
    if sent < 0 {
        return Err(io::Error::last_os_error());
    }

    let own = own_addresses(&net.interface);
    let deadline = Instant::now() + PROBE_WAIT;
    let mut buf = [0u8; 256];
    while Instant::now() < deadline {
        // SAFETY: plain data that recvfrom fills.
        let mut from: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
        let mut from_len = size_of::<libc::sockaddr_in6>() as libc::socklen_t;
        // SAFETY: valid buffers of the stated lengths.
        let n = unsafe {
            libc::recvfrom(
                fd,
                buf.as_mut_ptr().cast(),
                buf.len(),
                0,
                (&mut from as *mut libc::sockaddr_in6).cast(),
                &mut from_len,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => continue,
                _ => return Err(e),
            }
        }
        let source = Ipv6Addr::from(from.sin6_addr.s6_addr);
        if is_echo_reply(&buf[..n as usize], sequence) && is_mac(source, &own) {
            return Ok(source);
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

/// A TCP stream to the Mac over the USB network rather than the default one.
pub fn dial(peer: &Peer) -> io::Result<TcpStream> {
    // SAFETY: plain socket(2); ownership passes to TcpStream below.
    let fd = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh socket nobody else owns.
    let stream = unsafe { TcpStream::from_raw_fd(fd) };
    // Linux bounds a blocking connect(2) by SO_SNDTIMEO.
    stream.set_write_timeout(Some(DIAL_TIMEOUT))?;
    bind_to(peer.handle, fd);
    let to = sockaddr(*peer.mac.ip(), peer.mac.port(), peer.mac.scope_id());
    // SAFETY: a valid sockaddr_in6 of the stated length.
    let r = unsafe {
        libc::connect(
            fd,
            (&to as *const libc::sockaddr_in6).cast(),
            size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(stream)
}

/// The `debug.openloop.link` system property: `auto` (or unset), `adb`, `ncm` or `wifi`.
pub fn link_choice() -> LinkChoice {
    let mut value = [0 as libc::c_char; libc::PROP_VALUE_MAX as usize];
    // SAFETY: a NUL-terminated name and a buffer of PROP_VALUE_MAX bytes, as the call requires.
    let n =
        unsafe { libc::__system_property_get(c"debug.openloop.link".as_ptr(), value.as_mut_ptr()) };
    let text = if n > 0 {
        // SAFETY: the call wrote a NUL-terminated value.
        unsafe { CStr::from_ptr(value.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    } else {
        String::new()
    };
    LinkChoice::parse(&text).unwrap_or_else(|| {
        log::warn!("debug.openloop.link is auto, adb, ncm or wifi, not {text:?}; using auto");
        LinkChoice::Auto
    })
}

/// The outstanding `requestNetwork`. Dropping it does not release it; `release` does.
struct UsbRequest {
    connectivity: Global<JObject<'static>>,
    callback: Global<JObject<'static>>,
}

pub(crate) fn vm() -> JavaVM {
    // SAFETY: android-activity publishes the process's JavaVM in ndk-context before
    // android_main runs.
    unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) }
}

fn connectivity<'l>(env: &mut Env<'l>) -> jni::errors::Result<JObject<'l>> {
    // SAFETY: ndk-context holds a global reference to the Activity for the process's lifetime,
    // and a JObject deletes nothing when dropped.
    let context =
        unsafe { JObject::from_raw(env, ndk_context::android_context().context().cast()) };
    let name = env.new_string("connectivity")?;
    env.call_method(
        &context,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&name)],
    )?
    .l()
}

impl UsbRequest {
    /// Asks for the USB network without the internet or trusted capabilities, which it lacks.
    /// A plain `ConnectivityManager.NetworkCallback` is a concrete class, so no Java subclass
    /// is needed: its callbacks do nothing and the network is polled for instead. The consent
    /// dialog shows only while the app is in the foreground.
    fn request() -> jni::errors::Result<Self> {
        vm().attach_current_thread(|env| {
            let connectivity = connectivity(env)?;
            let builder = env.new_object(
                jni_str!("android/net/NetworkRequest$Builder"),
                jni_sig!("()V"),
                &[],
            )?;
            let sig = jni_sig!("(I)Landroid/net/NetworkRequest$Builder;");
            for capability in [NET_CAPABILITY_INTERNET, NET_CAPABILITY_TRUSTED] {
                env.call_method(
                    &builder,
                    jni_str!("removeCapability"),
                    &sig,
                    &[JValue::Int(capability)],
                )?;
            }
            env.call_method(
                &builder,
                jni_str!("addTransportType"),
                &sig,
                &[JValue::Int(TRANSPORT_USB)],
            )?;
            let request = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/net/NetworkRequest;"),
                    &[],
                )?
                .l()?;
            let callback = env.new_object(
                jni_str!("android/net/ConnectivityManager$NetworkCallback"),
                jni_sig!("()V"),
                &[],
            )?;
            env.call_method(
                &connectivity,
                jni_str!("requestNetwork"),
                jni_sig!(
                    "(Landroid/net/NetworkRequest;Landroid/net/ConnectivityManager$NetworkCallback;)V"
                ),
                &[JValue::Object(&request), JValue::Object(&callback)],
            )?;
            Ok(Self {
                connectivity: env.new_global_ref(connectivity)?,
                callback: env.new_global_ref(callback)?,
            })
        })
    }

    /// Gives the USB network back. Android throws IllegalArgumentException when it already
    /// dropped the request (a refused dialog); the attach catches it.
    fn release(self) {
        let released = vm().attach_current_thread(|env| -> jni::errors::Result<()> {
            env.call_method(
                &self.connectivity,
                jni_str!("unregisterNetworkCallback"),
                jni_sig!("(Landroid/net/ConnectivityManager$NetworkCallback;)V"),
                &[JValue::Object(&self.callback)],
            )?;
            Ok(())
        });
        match released {
            Ok(()) => log::info!("gave the USB network back"),
            Err(e) => log::info!("the USB network request had already ended ({e})"),
        }
    }
}

/// The network with TRANSPORT_USB, once the user has allowed it and the link is up.
fn usb_network() -> jni::errors::Result<Option<UsbNetwork>> {
    vm().attach_current_thread(|env| {
        let connectivity = connectivity(env)?;
        let networks = env
            .call_method(
                &connectivity,
                jni_str!("getAllNetworks"),
                jni_sig!("()[Landroid/net/Network;"),
                &[],
            )?
            .l()?;
        let networks = JObjectArray::<JObject>::cast_local(env, networks)?;
        for i in 0..networks.len(env)? {
            let network = networks.get_element(env, i)?;
            let caps = env
                .call_method(
                    &connectivity,
                    jni_str!("getNetworkCapabilities"),
                    jni_sig!("(Landroid/net/Network;)Landroid/net/NetworkCapabilities;"),
                    &[JValue::Object(&network)],
                )?
                .l()?;
            if caps.is_null() {
                continue;
            }
            let usb = env
                .call_method(
                    &caps,
                    jni_str!("hasTransport"),
                    jni_sig!("(I)Z"),
                    &[JValue::Int(TRANSPORT_USB)],
                )?
                .z()?;
            if !usb {
                continue;
            }
            let downstream_kbps = env
                .call_method(
                    &caps,
                    jni_str!("getLinkDownstreamBandwidthKbps"),
                    jni_sig!("()I"),
                    &[],
                )?
                .i()?;
            let handle = env
                .call_method(&network, jni_str!("getNetworkHandle"), jni_sig!("()J"), &[])?
                .j()? as u64;
            let props = env
                .call_method(
                    &connectivity,
                    jni_str!("getLinkProperties"),
                    jni_sig!("(Landroid/net/Network;)Landroid/net/LinkProperties;"),
                    &[JValue::Object(&network)],
                )?
                .l()?;
            if props.is_null() {
                continue;
            }
            let name = env
                .call_method(
                    &props,
                    jni_str!("getInterfaceName"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if name.is_null() {
                continue;
            }
            let interface = JString::cast_local(env, name)?.try_to_string(env)?;
            let scope_id = index_of(&interface);
            if scope_id == 0 {
                continue;
            }
            return Ok(Some(UsbNetwork {
                handle,
                scope_id,
                interface,
                downstream_kbps,
            }));
        }
        Ok(None)
    })
}

fn index_of(interface: &str) -> u32 {
    let Ok(name) = CString::new(interface) else {
        return 0;
    };
    // SAFETY: a NUL-terminated name.
    unsafe { libc::if_nametoindex(name.as_ptr()) }
}
