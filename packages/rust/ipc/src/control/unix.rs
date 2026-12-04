//! The control plane on Linux: a `SOCK_SEQPACKET` Unix socket per runtime, one request or reply
//! per packet, the session region's memfd passed as `SCM_RIGHTS` (docs/ARCHITECTURE.md
//! § Runtime ↔ openloopd). The socket sits in a folder only this user can enter, and each end
//! checks the other's uid (`SO_PEERCRED`): the stand-in for macOS's code-signing requirement.
//!
//! A request is its serial number, its operation and its arguments; a reply the serial it
//! answers, a `Status` and its results. `hello` carries the IPC version next in both, so any two
//! builds can refuse each other.

use std::io;
use std::mem::{size_of, zeroed};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::{
    CallError, ConnectOptions, Hello, NewSession, Peer, Service, SharedImage, Status,
    SwapchainDesc, Welcome,
};
use crate::records::HeadsetInfo;
use crate::region::SessionRegion;
use crate::{IPC_VERSION, Pod};

/// The largest request or reply.
const MAX_PACKET: usize = 1024;
/// The bytes of a name a request carries; names only reach logs.
const MAX_NAME_BYTES: usize = 256;

mod op {
    pub const HELLO: u8 = 1;
    pub const HEADSET: u8 = 2;
    pub const CREATE_SESSION: u8 = 3;
    pub const BEGIN_SESSION: u8 = 4;
    pub const END_SESSION: u8 = 5;
    pub const DESTROY_SESSION: u8 = 6;
    pub const CREATE_SWAPCHAIN: u8 = 7;
    pub const DESTROY_SWAPCHAIN: u8 = 8;
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn bytes(mut self, v: &[u8]) -> Self {
        self.0.extend_from_slice(v);
        self
    }
    /// Cut at a character boundary to [`MAX_NAME_BYTES`].
    fn str(self, v: &str) -> Self {
        let mut end = v.len().min(MAX_NAME_BYTES);
        while !v.is_char_boundary(end) {
            end -= 1;
        }
        self.u32(end as u32).bytes(&v.as_bytes()[..end])
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        if len > MAX_NAME_BYTES {
            return None;
        }
        Some(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
}

/// One end of a `SOCK_SEQPACKET` connection, or a listening socket.
struct Socket(OwnedFd);

impl Socket {
    fn new() -> io::Result<Socket> {
        // SAFETY: no pointers; the result is checked.
        let raw =
            unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a fresh descriptor this function owns.
        Ok(Socket(unsafe { OwnedFd::from_raw_fd(raw) }))
    }

    fn connect(path: &Path) -> io::Result<Socket> {
        let socket = Socket::new()?;
        let (address, len) = address(path)?;
        // SAFETY: a valid descriptor and an address of `len` bytes.
        let connected = unsafe {
            libc::connect(
                socket.raw(),
                (&raw const address).cast::<libc::sockaddr>(),
                len,
            )
        };
        if connected != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(socket)
    }

    fn bind(&self, path: &Path) -> io::Result<()> {
        let (address, len) = address(path)?;
        // SAFETY: a valid descriptor and an address of `len` bytes.
        let bound = unsafe {
            libc::bind(
                self.raw(),
                (&raw const address).cast::<libc::sockaddr>(),
                len,
            )
        };
        if bound != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn raw(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    /// The process on the other end, as the kernel saw it connect.
    fn peer(&self) -> io::Result<Peer> {
        // SAFETY: an out struct the kernel fills.
        let mut credentials: libc::ucred = unsafe { zeroed() };
        let mut len = size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: a valid descriptor and an out buffer of `len` bytes.
        let got = unsafe {
            libc::getsockopt(
                self.raw(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut credentials).cast(),
                &mut len,
            )
        };
        if got != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Peer {
            pid: credentials.pid,
            euid: credentials.uid,
            audit_token: None,
        })
    }

    /// Sends one packet, waiting for room in the peer's queue until `deadline` (`TimedOut`
    /// after it), or for as long as it takes without one.
    fn send(
        &self,
        packet: &[u8],
        fd: Option<&OwnedFd>,
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let mut iov = libc::iovec {
            iov_base: packet.as_ptr().cast_mut().cast(),
            iov_len: packet.len(),
        };
        // u64s keep the buffer aligned for cmsghdr.
        let mut control = [0u64; 4];
        // SAFETY: an all-zero msghdr is valid; the fields used are set below.
        let mut message: libc::msghdr = unsafe { zeroed() };
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        if let Some(fd) = fd {
            message.msg_control = control.as_mut_ptr().cast();
            // SAFETY: CMSG_SPACE only computes a size.
            message.msg_controllen = unsafe { libc::CMSG_SPACE(size_of::<RawFd>() as u32) } as _;
            // SAFETY: the buffer holds one descriptor's cmsghdr, and `message` points at it.
            unsafe {
                let header = libc::CMSG_FIRSTHDR(&message);
                (*header).cmsg_level = libc::SOL_SOCKET;
                (*header).cmsg_type = libc::SCM_RIGHTS;
                (*header).cmsg_len = libc::CMSG_LEN(size_of::<RawFd>() as u32) as _;
                libc::CMSG_DATA(header)
                    .cast::<RawFd>()
                    .write_unaligned(fd.as_raw_fd());
            }
        }
        let flags = match deadline {
            Some(_) => libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT,
            None => libc::MSG_NOSIGNAL,
        };
        loop {
            // SAFETY: `message` points at live buffers. MSG_NOSIGNAL turns a gone peer into
            // EPIPE, not SIGPIPE.
            if unsafe { libc::sendmsg(self.raw(), &message, flags) } >= 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            match (error.kind(), deadline) {
                (io::ErrorKind::Interrupted, _) => {}
                // The peer's queue is full: a peer that stopped reading, with timed-out requests
                // piled up in it.
                (io::ErrorKind::WouldBlock, Some(deadline)) => {
                    if !self.ready_by(libc::POLLOUT, deadline)? {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                }
                _ => return Err(error),
            }
        }
    }

    /// One packet and the first descriptor it carried, any others closed; `None` once the peer
    /// is gone.
    fn receive(&self, buffer: &mut [u8]) -> io::Result<Option<(usize, Option<OwnedFd>)>> {
        let mut iov = libc::iovec {
            iov_base: buffer.as_mut_ptr().cast(),
            iov_len: buffer.len(),
        };
        let mut control = [0u64; 8];
        // SAFETY: an all-zero msghdr is valid; the fields used are set below.
        let mut message: libc::msghdr = unsafe { zeroed() };
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = size_of::<[u64; 8]>() as _;
        let received = loop {
            // SAFETY: `message` points at live buffers of the lengths it gives.
            let received =
                unsafe { libc::recvmsg(self.raw(), &mut message, libc::MSG_CMSG_CLOEXEC) };
            if received >= 0 {
                break received as usize;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        };
        let mut fds = Vec::new();
        // SAFETY: the kernel filled the control buffer, and the macros stay within the length
        // it reported.
        unsafe {
            let mut header = libc::CMSG_FIRSTHDR(&message);
            while !header.is_null() {
                if (*header).cmsg_level == libc::SOL_SOCKET
                    && (*header).cmsg_type == libc::SCM_RIGHTS
                {
                    let data = libc::CMSG_DATA(header).cast::<RawFd>();
                    let bytes = (*header).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                    for i in 0..bytes / size_of::<RawFd>() {
                        fds.push(OwnedFd::from_raw_fd(data.add(i).read_unaligned()));
                    }
                }
                header = libc::CMSG_NXTHDR(&message, header);
            }
        }
        if received == 0 && fds.is_empty() {
            return Ok(None);
        }
        if message.msg_flags & libc::MSG_TRUNC != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "a packet longer than any this protocol sends",
            ));
        }
        Ok(Some((received, fds.into_iter().next())))
    }

    /// Whether a packet, or the peer's end, arrived before `deadline`.
    fn readable_by(&self, deadline: Instant) -> io::Result<bool> {
        self.ready_by(libc::POLLIN, deadline)
    }

    /// Whether any of `events`, or the peer's end, happened before `deadline`.
    fn ready_by(&self, events: libc::c_short, deadline: Instant) -> io::Result<bool> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut poll = libc::pollfd {
                fd: self.raw(),
                events,
                revents: 0,
            };
            // Rounded up, so a wait never ends just short of the deadline.
            let ms = left.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32;
            // SAFETY: one valid pollfd.
            match unsafe { libc::poll(&mut poll, 1, ms) } {
                0 if left.is_zero() => return Ok(false),
                0 => {}
                1.. => return Ok(true),
                _ => {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        return Err(error);
                    }
                }
            }
        }
    }

    /// Ends the connection under every copy of the descriptor: the peer and this process's own
    /// threads see it at once.
    fn shut(&self) {
        // SAFETY: a valid descriptor.
        unsafe { libc::shutdown(self.raw(), libc::SHUT_RDWR) };
    }
}

fn address(path: &Path) -> io::Result<(libc::sockaddr_un, libc::socklen_t)> {
    use std::os::unix::ffi::OsStrExt;

    // SAFETY: an all-zero sockaddr_un is valid.
    let mut address: libc::sockaddr_un = unsafe { zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() >= address.sun_path.len() || bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} cannot be a socket's path", path.display()),
        ));
    }
    for (to, from) in address.sun_path.iter_mut().zip(bytes) {
        *to = *from as libc::c_char;
    }
    let len = (size_of::<libc::sa_family_t>() + bytes.len() + 1) as libc::socklen_t;
    Ok((address, len))
}

fn this_user() -> u32 {
    // SAFETY: no preconditions.
    unsafe { libc::geteuid() }
}

/// Makes `dir` if need be, and refuses one another user could write into: whoever can could
/// put their own socket where `openloopd`'s belongs.
fn private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != this_user() || meta.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} is not a folder only this user can write to",
                dir.display()
            ),
        ));
    }
    Ok(())
}

/// Accepts connections from processes of this user only, and serves each on its own thread
/// with `service`. Dropping it removes its socket and ends every connection it accepted, as
/// `openloopd` exiting would.
pub struct Listener {
    path: PathBuf,
    socket: Arc<Socket>,
    connections: Arc<Mutex<Vec<Weak<Socket>>>>,
    accept: Option<JoinHandle<()>>,
    /// The lock on `path`, released only after `drop` has removed the socket, so no successor
    /// can have put its own there yet.
    _claim: std::fs::File,
}

impl Listener {
    /// `openloopd`: listens as service `name` (`crate::socket_path`).
    pub fn service(name: &str, service: Arc<dyn Service>) -> io::Result<Listener> {
        Listener::bind(&crate::socket_path(name), service)
    }

    /// Listens on `path`. The path is claimed first, by a lock on `<path>.lock` held as long as
    /// the listener lives: a claim another `openloopd` holds, or a socket something answers on,
    /// is left alone (`AddrInUse`). A socket nothing answers on is stale, and replaced; anything
    /// else at `path` is refused (`AlreadyExists`). The socket is bound under a temporary name
    /// and renamed into place once it listens, so a runtime never meets a half-made one.
    pub fn bind(path: &Path, service: Arc<dyn Service>) -> io::Result<Listener> {
        use std::os::unix::fs::FileTypeExt;

        let dir = path.parent().unwrap_or(Path::new("/"));
        private_dir(dir)?;
        let claim = claim(path)?;
        match std::fs::symlink_metadata(path) {
            Ok(meta) if !meta.file_type().is_socket() => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} is there and is not a socket", path.display()),
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if Socket::connect(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("another openloopd answers on {}", path.display()),
            ));
        }
        let temporary = dir.join(format!(".{}.{}.sock", std::process::id(), unique()));
        let socket = Socket::new()?;
        let listening = (|| {
            use std::os::unix::fs::PermissionsExt;

            socket.bind(&temporary)?;
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
            // SAFETY: a bound socket.
            if unsafe { libc::listen(socket.raw(), 16) } != 0 {
                return Err(io::Error::last_os_error());
            }
            std::fs::rename(&temporary, path)
        })();
        if let Err(e) = listening {
            let _ = std::fs::remove_file(&temporary);
            return Err(e);
        }
        let socket = Arc::new(socket);
        let connections = Arc::new(Mutex::new(Vec::new()));
        let accept = {
            let (socket, connections) = (socket.clone(), connections.clone());
            thread::Builder::new()
                .name("openloopd-ipc-accept".into())
                .spawn(move || accept(&socket, &connections, service))?
        };
        Ok(Listener {
            path: path.to_owned(),
            socket,
            connections,
            accept: Some(accept),
            _claim: claim,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // accept(2) fails on a listening socket that is shut, which ends the accept thread.
        self.socket.shut();
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        for connection in lock(&self.connections).drain(..) {
            if let Some(connection) = connection.upgrade() {
                connection.shut();
            }
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Takes `<path>.lock` for one listener, or fails with `AddrInUse` while another holds it. The
/// kernel lets go when its process does, however that ends. The file itself stays: removing it
/// would let two binds lock two different files.
fn claim(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;

    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&name)?;
    // SAFETY: a valid descriptor.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let error = io::Error::last_os_error();
        return Err(match error.kind() {
            io::ErrorKind::WouldBlock => io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("another openloopd holds {}", path.display()),
            ),
            _ => error,
        });
    }
    Ok(file)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unique() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn accept(listener: &Socket, connections: &Mutex<Vec<Weak<Socket>>>, service: Arc<dyn Service>) {
    loop {
        // SAFETY: a listening socket; no address is asked for.
        let raw = unsafe {
            libc::accept4(
                listener.raw(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                libc::SOCK_CLOEXEC,
            )
        };
        if raw < 0 {
            match io::Error::last_os_error().raw_os_error() {
                Some(libc::EINTR | libc::ECONNABORTED) => continue,
                // Out of descriptors or memory: wait instead of spinning.
                Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM) => {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                // EINVAL: the listener was shut.
                _ => return,
            }
        }
        // SAFETY: a fresh descriptor this loop owns.
        let connection = Arc::new(Socket(unsafe { OwnedFd::from_raw_fd(raw) }));
        let Ok(peer) = connection.peer() else {
            continue;
        };
        if peer.euid != this_user() {
            continue;
        }
        {
            let mut connections = lock(connections);
            connections.retain(|connection| connection.strong_count() > 0);
            connections.push(Arc::downgrade(&connection));
        }
        let service = service.clone();
        let _ = thread::Builder::new()
            .name(format!("openloopd-ipc-{}", peer.pid))
            .spawn(move || serve(&connection, peer, &*service));
    }
}

/// One connection's calls in the order they came, as NSXPC delivers them on a connection's
/// serial queue.
fn serve(connection: &Socket, peer: Peer, service: &dyn Service) {
    let mut greeted = false;
    let mut buffer = [0u8; MAX_PACKET];
    loop {
        let packet = match connection.receive(&mut buffer) {
            Ok(Some((len, _))) => &buffer[..len],
            Ok(None) | Err(_) => break,
        };
        let mut request = Reader(packet);
        let Some(serial) = request.u32() else {
            break;
        };
        let (reply, fd) = answer(service, &peer, &mut greeted, request);
        let reply = Writer::default().u32(serial).bytes(&reply.0).0;
        if connection.send(&reply, fd.as_ref(), None).is_err() {
            break;
        }
    }
    service.disconnected(&peer);
}

fn answer(
    service: &dyn Service,
    peer: &Peer,
    greeted: &mut bool,
    mut request: Reader,
) -> (Writer, Option<OwnedFd>) {
    let status = |status: Status| Writer::default().u32(status as u32);
    let Some(operation) = request.u8() else {
        return (status(Status::Failed), None);
    };
    if operation == op::HELLO {
        let refuse = |s: Status| status(s).u32(IPC_VERSION);
        let Some(ipc_version) = request.u32() else {
            return (refuse(Status::Failed), None);
        };
        if ipc_version != IPC_VERSION {
            return (refuse(Status::VersionMismatch), None);
        }
        let hello = (|| {
            let api_version = request.u64()?;
            Some(Hello {
                ipc_version,
                application: request.str()?,
                engine: request.str()?,
                api_version,
            })
        })();
        let Some(hello) = hello else {
            return (refuse(Status::Failed), None);
        };
        return match service.hello(peer, &hello) {
            Ok(welcome) => {
                *greeted = true;
                let reply = status(Status::Ok)
                    .u32(IPC_VERSION)
                    .u64(welcome.registry_id)
                    .u64(welcome.boot_id);
                let reply = match welcome.headset {
                    Some(info) => reply.u8(1).bytes(info.as_bytes()),
                    None => reply.u8(0),
                };
                (reply, None)
            }
            Err(s) => (refuse(s), None),
        };
    }
    if !*greeted {
        return (status(Status::NotGreeted), None);
    }
    match operation {
        op::HEADSET => match service.headset(peer) {
            Ok(info) => (status(Status::Ok).bytes(info.as_bytes()), None),
            Err(s) => (status(s), None),
        },
        op::CREATE_SESSION => match service.create_session(peer) {
            Ok(grant) => (status(Status::Ok).u64(grant.session), Some(grant.region)),
            Err(s) => (status(s), None),
        },
        op::BEGIN_SESSION | op::END_SESSION | op::DESTROY_SESSION => {
            let Some(session) = request.u64() else {
                return (status(Status::Failed), None);
            };
            let result = match operation {
                op::BEGIN_SESSION => service.begin_session(peer, session),
                op::END_SESSION => service.end_session(peer, session),
                _ => service.destroy_session(peer, session),
            };
            (status(result), None)
        }
        op::CREATE_SWAPCHAIN => {
            let call = (|| {
                let session = request.u64()?;
                let desc = SwapchainDesc {
                    pixel_format: request.u64()?,
                    width: request.u32()?,
                    height: request.u32()?,
                    array_length: request.u32()?,
                    mipmap_level_count: request.u32()?,
                    usage: request.u64()?,
                };
                Some((session, desc))
            })();
            let Some((session, desc)) = call else {
                return (status(Status::Failed), None);
            };
            match service.create_swapchain(peer, session, &desc) {
                // A `SharedImage` cannot exist on Linux, so the grant holds none to send.
                Ok(grant) => (status(Status::Ok).u64(grant.swapchain), None),
                Err(s) => (status(s), None),
            }
        }
        op::DESTROY_SWAPCHAIN => match (request.u64(), request.u64()) {
            (Some(session), Some(swapchain)) => (
                status(service.destroy_swapchain(peer, session, swapchain)),
                None,
            ),
            _ => (status(Status::Failed), None),
        },
        _ => (status(Status::Unsupported), None),
    }
}

struct Connection {
    socket: Arc<Socket>,
    peer: Peer,
    serial: u32,
    /// Set by whichever sees the connection end first, the watcher thread or a failed call, so
    /// `on_interrupted` runs once per connection; set beforehand when this side ends it.
    lost: Arc<AtomicBool>,
}

/// The runtime's side: one connection to `openloopd`, made on the first call, and again on the
/// first call after the one before was lost. A call waits at most the timeout; its reply, if it
/// comes later, is recognised by its serial and dropped.
pub struct Client {
    path: PathBuf,
    timeout: Duration,
    connection: Mutex<Option<Connection>>,
    on_interrupted: Option<Arc<dyn Fn() + Send + Sync>>,
    on_invalidated: Option<Box<dyn Fn() + Send + Sync>>,
}

impl Client {
    /// `service` is a name in `crate::socket_dir` or a socket's path. Never fails: a missing
    /// service fails the first call with `Connection`.
    pub fn connect(service: &str, options: ConnectOptions) -> Client {
        Client {
            path: crate::socket_path(service),
            timeout: options.timeout,
            connection: Mutex::new(None),
            on_interrupted: options.on_interrupted.map(Arc::from),
            on_invalidated: options.on_invalidated,
        }
    }

    /// `openloopd` as the kernel reported it when this client connected; all zero before the
    /// first call.
    pub fn peer(&self) -> Peer {
        lock(&self.connection)
            .as_ref()
            .map_or(Peer::default(), |connection| connection.peer)
    }

    pub fn hello(
        &self,
        application: &str,
        engine: &str,
        api_version: u64,
    ) -> Result<Welcome, CallError> {
        self.hello_as(IPC_VERSION, application, engine, api_version)
    }

    pub(crate) fn hello_as(
        &self,
        ipc_version: u32,
        application: &str,
        engine: &str,
        api_version: u64,
    ) -> Result<Welcome, CallError> {
        let request = Writer::default()
            .u8(op::HELLO)
            .u32(ipc_version)
            .u64(api_version)
            .str(application)
            .str(engine);
        let (reply, _) = self.call(request)?;
        let mut reply = Reader(&reply);
        let status = reply.u32().ok_or(CallError::BadReply("empty"))?;
        let version = reply.u32().ok_or(CallError::BadReply("no version"))?;
        match Status::from_wire(status) {
            Status::Ok => {}
            Status::VersionMismatch => return Err(CallError::Version { openloopd: version }),
            status => return Err(CallError::Refused(status)),
        }
        let welcome = (|| Some((reply.u64()?, reply.u64()?, reply.u8()?)))();
        let (registry_id, boot_id, has_headset) =
            welcome.ok_or(CallError::BadReply("a short welcome"))?;
        let headset = match has_headset {
            0 => None,
            _ => Some(
                HeadsetInfo::from_bytes(reply.0)
                    .ok_or(CallError::BadReply("headset data of the wrong size"))?,
            ),
        };
        Ok(Welcome {
            registry_id,
            boot_id,
            headset,
        })
    }

    /// `None` while no headset is connected.
    pub fn headset(&self) -> Result<Option<HeadsetInfo>, CallError> {
        let (reply, _) = self.call(Writer::default().u8(op::HEADSET))?;
        let mut reply = Reader(&reply);
        match Status::from_wire(reply.u32().ok_or(CallError::BadReply("empty"))?) {
            Status::Ok => HeadsetInfo::from_bytes(reply.0)
                .map(Some)
                .ok_or(CallError::BadReply("headset data of the wrong size")),
            Status::NoHeadset => Ok(None),
            status => Err(CallError::Refused(status)),
        }
    }

    /// Maps the session's region and checks it is a layout this build reads.
    pub fn create_session(&self) -> Result<NewSession, CallError> {
        let (reply, fd) = self.call(Writer::default().u8(op::CREATE_SESSION))?;
        let mut reply = Reader(&reply);
        match Status::from_wire(reply.u32().ok_or(CallError::BadReply("empty"))?) {
            Status::Ok => {}
            status => return Err(CallError::Refused(status)),
        }
        let session = reply.u64().ok_or(CallError::BadReply("no session"))?;
        let region = fd.ok_or(CallError::BadReply("no region"))?;
        let region = SessionRegion::map(&region).map_err(CallError::Region)?;
        Ok(NewSession {
            session,
            region,
            app_ready: None,
            compositor_done: None,
        })
    }

    pub fn begin_session(&self, session: u64) -> Result<(), CallError> {
        self.status_call(Writer::default().u8(op::BEGIN_SESSION).u64(session))
    }

    pub fn end_session(&self, session: u64) -> Result<(), CallError> {
        self.status_call(Writer::default().u8(op::END_SESSION).u64(session))
    }

    pub fn destroy_session(&self, session: u64) -> Result<(), CallError> {
        self.status_call(Writer::default().u8(op::DESTROY_SESSION).u64(session))
    }

    /// No image crosses processes on Linux yet, so the list is always empty.
    pub fn create_swapchain(
        &self,
        session: u64,
        desc: &SwapchainDesc,
    ) -> Result<(u64, Vec<SharedImage>), CallError> {
        let request = Writer::default()
            .u8(op::CREATE_SWAPCHAIN)
            .u64(session)
            .u64(desc.pixel_format)
            .u32(desc.width)
            .u32(desc.height)
            .u32(desc.array_length)
            .u32(desc.mipmap_level_count)
            .u64(desc.usage);
        let (reply, _) = self.call(request)?;
        let mut reply = Reader(&reply);
        match Status::from_wire(reply.u32().ok_or(CallError::BadReply("empty"))?) {
            Status::Ok => Ok((
                reply.u64().ok_or(CallError::BadReply("no swapchain"))?,
                Vec::new(),
            )),
            status => Err(CallError::Refused(status)),
        }
    }

    pub fn destroy_swapchain(&self, session: u64, swapchain: u64) -> Result<(), CallError> {
        let request = Writer::default()
            .u8(op::DESTROY_SWAPCHAIN)
            .u64(session)
            .u64(swapchain);
        self.status_call(request)
    }

    fn status_call(&self, request: Writer) -> Result<(), CallError> {
        let (reply, _) = self.call(request)?;
        match Status::from_wire(Reader(&reply).u32().ok_or(CallError::BadReply("empty"))?) {
            Status::Ok => Ok(()),
            status => Err(CallError::Refused(status)),
        }
    }

    /// Sends `request` and waits for its reply, which comes back without its serial.
    fn call(&self, request: Writer) -> Result<(Vec<u8>, Option<OwnedFd>), CallError> {
        let deadline = Instant::now() + self.timeout;
        let mut connection = lock(&self.connection);
        if connection
            .as_ref()
            .is_some_and(|connection| connection.lost.load(Ordering::Acquire))
        {
            *connection = None;
        }
        let connected = match connection.as_mut() {
            Some(connected) => connected,
            None => connection.insert(self.open()?),
        };
        connected.serial = connected.serial.wrapping_add(1);
        let serial = connected.serial;
        let packet = Writer::default().u32(serial).bytes(&request.0).0;
        let result = exchange(&connected.socket, &packet, serial, deadline);
        if let Err(CallError::Connection { .. }) = &result {
            connected.socket.shut();
            if !connected.lost.swap(true, Ordering::AcqRel)
                && let Some(interrupted) = &self.on_interrupted
            {
                interrupted();
            }
            *connection = None;
        }
        result
    }

    fn open(&self) -> Result<Connection, CallError> {
        let socket = Socket::connect(&self.path).map_err(|e| {
            if let Some(invalidated) = &self.on_invalidated {
                invalidated();
            }
            CallError::Connection {
                code: e.raw_os_error().unwrap_or(0) as isize,
                description: format!("{}: {e}", self.path.display()),
            }
        })?;
        let peer = socket.peer().map_err(lost)?;
        if peer.euid != this_user() {
            return Err(CallError::Connection {
                code: libc::EPERM as isize,
                description: format!(
                    "{} is served by uid {}, not this user",
                    self.path.display(),
                    peer.euid
                ),
            });
        }
        let lost_flag = Arc::new(AtomicBool::new(false));
        // A copy of the descriptor the watcher polls without reading, so every reply stays the
        // caller's; `Socket::shut` ends both.
        let watched = Socket(socket.0.try_clone().map_err(lost)?);
        let (interrupted, seen) = (self.on_interrupted.clone(), lost_flag.clone());
        thread::Builder::new()
            .name("openloop-ipc-watch".into())
            .spawn(move || {
                let mut poll = libc::pollfd {
                    fd: watched.raw(),
                    events: libc::POLLRDHUP,
                    revents: 0,
                };
                // SAFETY: one valid pollfd; POLLHUP and POLLERR are reported unasked.
                while unsafe { libc::poll(&mut poll, 1, -1) } < 0
                    && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
                {
                }
                if !seen.swap(true, Ordering::AcqRel)
                    && let Some(interrupted) = interrupted
                {
                    interrupted();
                }
            })
            .map_err(lost)?;
        Ok(Connection {
            socket: Arc::new(socket),
            peer,
            serial: 0,
            lost: lost_flag,
        })
    }
}

fn exchange(
    socket: &Socket,
    packet: &[u8],
    serial: u32,
    deadline: Instant,
) -> Result<(Vec<u8>, Option<OwnedFd>), CallError> {
    match socket.send(packet, None, Some(deadline)) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::TimedOut => return Err(CallError::TimedOut),
        Err(e) => return Err(lost(e)),
    }
    let mut buffer = vec![0; MAX_PACKET];
    loop {
        if !socket.readable_by(deadline).map_err(lost)? {
            return Err(CallError::TimedOut);
        }
        let Some((len, fd)) = socket.receive(&mut buffer).map_err(lost)? else {
            return Err(lost(io::ErrorKind::UnexpectedEof.into()));
        };
        let mut reply = Reader(&buffer[..len]);
        // Anything else answers a call that timed out; dropping it closes what it carried.
        if reply.u32() == Some(serial) {
            return Ok((reply.0.to_vec(), fd));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(connection) = lock(&self.connection).take() {
            connection.lost.store(true, Ordering::Release);
            connection.socket.shut();
        }
    }
}

fn lost(e: io::Error) -> CallError {
    CallError::Connection {
        code: e.raw_os_error().unwrap_or(0) as isize,
        description: e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::SessionGrant;
    use crate::now_ns;
    use crate::records::Message;
    use crate::testing::{self, TestService};

    /// A folder of the test's own, removed when it drops.
    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Dir {
            let dir = std::env::temp_dir().join(format!(
                "openloop-ipc-{}-{}",
                std::process::id(),
                unique()
            ));
            private_dir(&dir).unwrap();
            Dir(dir)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn options(timeout: Duration) -> ConnectOptions {
        ConnectOptions {
            timeout,
            ..ConnectOptions::default()
        }
    }

    fn connect(dir: &Dir, service: Arc<dyn Service>, timeout: Duration) -> (Listener, Client) {
        let path = dir.join("test.sock");
        let listener = Listener::bind(&path, service).unwrap();
        let client = Client::connect(path.to_str().unwrap(), options(timeout));
        (listener, client)
    }

    type Callback = Option<Box<dyn Fn() + Send + Sync>>;

    fn counter() -> (Arc<AtomicU64>, Callback) {
        let count = Arc::new(AtomicU64::new(0));
        let counted = count.clone();
        let callback: Box<dyn Fn() + Send + Sync> = Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        (count, Some(callback))
    }

    fn eventually(done: impl Fn() -> bool) -> bool {
        let deadline = Instant::now() + testing::PATIENCE;
        while !done() {
            if Instant::now() > deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }

    #[test]
    fn a_session_over_a_unix_socket() {
        let dir = Dir::new();
        let (_listener, client) =
            connect(&dir, Arc::new(TestService::default()), testing::PATIENCE);
        assert!(matches!(
            client.create_session(),
            Err(CallError::Refused(Status::NotGreeted))
        ));
        let welcome = client.hello("openloop-ipc tests", "none", 1).unwrap();
        assert_eq!(welcome.headset, Some(testing::headset_info()));
        assert_eq!(client.headset().unwrap(), Some(testing::headset_info()));
        assert_eq!(client.peer().pid, std::process::id() as i32);
        assert_eq!(client.peer().euid, this_user());

        let session = client.create_session().unwrap();
        assert_eq!(session.region.info().session, session.session);
        assert_eq!(session.region.info().boot_id, welcome.boot_id);
        client.begin_session(session.session).unwrap();
        let region = &session.region;
        assert_eq!(
            region.headset.latest().unwrap().value,
            testing::headset_info()
        );
        assert_eq!(
            region.state.latest().unwrap().value,
            testing::session_state()
        );
        let mut events = region.to_app.consumer();
        let first = region.to_app.pop(&mut events).unwrap().unwrap().decode();
        assert_eq!(
            first,
            Ok(Message::Focus {
                focused: true,
                at_mac_ns: 5
            })
        );

        // The service answers through the memory it sent as a memfd, woken by the doorbell.
        let mut to_openloopd = region.to_openloopd.producer();
        let mut seen = region.app_bell.rings();
        let echo = Message::Echo {
            value: 7,
            sent_mac_ns: 99,
        };
        region
            .to_openloopd
            .push(&mut to_openloopd, &echo.into())
            .unwrap();
        region.openloopd_bell.ring();
        let deadline = now_ns() + 5_000_000_000;
        let echoed = loop {
            match region.to_app.pop(&mut events).unwrap().map(|e| e.decode()) {
                Some(Ok(Message::Echo { sent_mac_ns, .. })) => break sent_mac_ns,
                Some(_) => continue,
                None => {}
            }
            assert!(now_ns() < deadline, "no echo");
            region.app_bell.wait(seen, Some(deadline)).unwrap();
            seen = region.app_bell.rings();
        };
        assert_eq!(echoed, 99);

        let unknown = client.begin_session(session.session + 100);
        assert!(
            matches!(unknown, Err(CallError::Refused(Status::UnknownSession))),
            "{unknown:?}"
        );
        let desc = SwapchainDesc {
            pixel_format: 80,
            width: 64,
            height: 64,
            array_length: 2,
            mipmap_level_count: 1,
            usage: 5,
        };
        let swapchain = client.create_swapchain(session.session, &desc);
        assert!(
            matches!(swapchain, Err(CallError::Refused(Status::Unsupported))),
            "{swapchain:?}"
        );
        client.end_session(session.session).unwrap();
        client.destroy_session(session.session).unwrap();
        let gone = client.destroy_session(session.session);
        assert!(
            matches!(gone, Err(CallError::Refused(Status::UnknownSession))),
            "{gone:?}"
        );
    }

    #[test]
    fn another_ipc_version_is_refused() {
        let dir = Dir::new();
        let (_listener, client) =
            connect(&dir, Arc::new(TestService::default()), testing::PATIENCE);
        let refused = client.hello_as(IPC_VERSION + 1, "old runtime", "none", 1);
        assert!(
            matches!(
                refused,
                Err(CallError::Version {
                    openloopd: IPC_VERSION
                })
            ),
            "{refused:?}"
        );
        let ungreeted = client.headset();
        assert!(
            matches!(ungreeted, Err(CallError::Refused(Status::NotGreeted))),
            "{ungreeted:?}"
        );
    }

    #[test]
    fn a_missing_service_fails_the_call_quickly() {
        let dir = Dir::new();
        let (invalidated, on_invalidated) = counter();
        let client = Client::connect(
            dir.join("nobody.sock").to_str().unwrap(),
            ConnectOptions {
                on_invalidated,
                ..options(Duration::from_secs(5))
            },
        );
        let started = Instant::now();
        let failed = client.hello("openloop-ipc tests", "none", 1);
        assert!(
            matches!(failed, Err(CallError::Connection { code, .. }) if code == libc::ENOENT as isize),
            "{failed:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(invalidated.load(Ordering::SeqCst), 1);
    }

    struct Stuck;

    impl Service for Stuck {
        fn hello(&self, _: &Peer, _: &Hello) -> Result<Welcome, Status> {
            thread::sleep(Duration::from_millis(500));
            Err(Status::Failed)
        }
        fn headset(&self, _: &Peer) -> Result<HeadsetInfo, Status> {
            Err(Status::NoHeadset)
        }
        fn create_session(&self, _: &Peer) -> Result<SessionGrant, Status> {
            Err(Status::Failed)
        }
        fn begin_session(&self, _: &Peer, _: u64) -> Status {
            Status::Failed
        }
        fn end_session(&self, _: &Peer, _: u64) -> Status {
            Status::Failed
        }
        fn destroy_session(&self, _: &Peer, _: u64) -> Status {
            Status::Failed
        }
        fn disconnected(&self, _: &Peer) {}
    }

    #[test]
    fn a_stuck_service_times_out_and_its_late_reply_is_dropped() {
        let dir = Dir::new();
        let (_listener, client) = connect(&dir, Arc::new(Stuck), Duration::from_millis(100));
        let started = Instant::now();
        let stuck = client.hello("openloop-ipc tests", "none", 1);
        assert!(matches!(stuck, Err(CallError::TimedOut)), "{stuck:?}");
        assert!(started.elapsed() < Duration::from_millis(400));

        // By now the hello's late refusal waits unread, ahead of this call's answer.
        thread::sleep(Duration::from_millis(600));
        let ungreeted = client.headset();
        assert!(
            matches!(ungreeted, Err(CallError::Refused(Status::NotGreeted))),
            "{ungreeted:?}"
        );
    }

    #[test]
    fn a_gone_service_interrupts_and_the_next_call_reaches_its_successor() {
        let dir = Dir::new();
        let path = dir.join("restart.sock");
        let listener = Listener::bind(&path, Arc::new(TestService::default())).unwrap();
        let (interrupted, on_interrupted) = counter();
        let client = Client::connect(
            path.to_str().unwrap(),
            ConnectOptions {
                on_interrupted,
                ..options(testing::PATIENCE)
            },
        );
        let before = client.hello("openloop-ipc tests", "none", 1).unwrap();
        drop(listener);
        assert!(eventually(|| interrupted.load(Ordering::SeqCst) == 1));

        let _successor = Listener::bind(&path, Arc::new(TestService::default())).unwrap();
        let ungreeted = client.headset();
        assert!(
            matches!(ungreeted, Err(CallError::Refused(Status::NotGreeted))),
            "{ungreeted:?}"
        );
        let after = client.hello("openloop-ipc tests", "none", 1).unwrap();
        assert_ne!(after.boot_id, before.boot_id);
        assert_eq!(interrupted.load(Ordering::SeqCst), 1);

        drop(client);
        thread::sleep(Duration::from_millis(50));
        assert_eq!(
            interrupted.load(Ordering::SeqCst),
            1,
            "a client ending its own connection is no interruption"
        );
    }

    #[test]
    fn a_live_socket_is_left_alone_and_a_stale_one_replaced() {
        let dir = Dir::new();
        let path = dir.join("live.sock");
        let live = Listener::bind(&path, Arc::new(TestService::default())).unwrap();
        let second = Listener::bind(&path, Arc::new(TestService::default()));
        assert_eq!(
            second.err().map(|e| e.kind()),
            Some(io::ErrorKind::AddrInUse)
        );
        drop(live);
        assert!(!path.exists());

        // A socket file nothing listens on any more, as a killed openloopd leaves behind.
        let stale = dir.join("stale.sock");
        Socket::new().unwrap().bind(&stale).unwrap();
        assert!(stale.exists());
        let replaced = Listener::bind(&stale, Arc::new(TestService::default()));
        assert!(replaced.is_ok(), "{:?}", replaced.err());
    }

    #[test]
    fn a_path_that_is_not_a_socket_is_left_alone() {
        let dir = Dir::new();
        let path = dir.join("file.sock");
        std::fs::write(&path, b"not a socket").unwrap();
        let refused = Listener::bind(&path, Arc::new(TestService::default()));
        assert_eq!(
            refused.err().map(|e| e.kind()),
            Some(io::ErrorKind::AlreadyExists)
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"not a socket");
    }

    #[test]
    fn concurrent_binds_leave_one_listener() {
        let dir = Dir::new();
        let path = dir.join("race.sock");
        let bound: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                thread::spawn(move || Listener::bind(&path, Arc::new(TestService::default())))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|bind| bind.join().unwrap())
            .collect();
        let (listening, refused): (Vec<_>, Vec<_>) = bound.into_iter().partition(Result::is_ok);
        assert_eq!(listening.len(), 1);
        assert!(
            refused
                .iter()
                .all(|e| e.as_ref().err().map(|e| e.kind()) == Some(io::ErrorKind::AddrInUse))
        );
    }

    #[test]
    fn a_service_that_stops_reading_times_the_send_out() {
        let dir = Dir::new();
        let path = dir.join("full.sock");
        // Listens but never accepts, so nothing ever reads the requests queued for it.
        let socket = Socket::new().unwrap();
        socket.bind(&path).unwrap();
        // SAFETY: a bound socket.
        assert_eq!(unsafe { libc::listen(socket.raw(), 1) }, 0);
        let client = Client::connect(path.to_str().unwrap(), options(Duration::from_millis(2)));
        // More requests than the kernel queues for one reader (`net.unix.max_dgram_qlen`), so
        // the later ones find no room; each call still waits its timeout at most.
        for _ in 0..2000 {
            let started = Instant::now();
            let call = client.headset();
            assert!(matches!(call, Err(CallError::TimedOut)), "{call:?}");
            assert!(started.elapsed() < Duration::from_secs(1));
        }
    }

    #[test]
    fn a_folder_others_can_write_is_refused() {
        use std::os::unix::fs::PermissionsExt;

        let dir = Dir::new();
        std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o777)).unwrap();
        let refused = Listener::bind(&dir.join("x.sock"), Arc::new(TestService::default()));
        assert_eq!(
            refused.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
    }

    #[test]
    fn a_region_that_could_shrink_is_refused() {
        // SAFETY: a valid name; checked below.
        let raw = unsafe { libc::memfd_create(c"unsealed".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(raw >= 0);
        // SAFETY: a fresh descriptor this test owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        // SAFETY: a valid descriptor.
        assert_eq!(unsafe { libc::ftruncate(raw, 1 << 20) }, 0);
        assert!(matches!(
            SessionRegion::map(&fd),
            Err(crate::RegionError::NotShmem)
        ));
    }
}
