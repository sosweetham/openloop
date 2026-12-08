//! Links carry protocol messages to one headset. `Transport` yields a `Link` per connecting
//! headset; USB comes over USB networking or an `adb reverse` tunnel, and Wi-Fi as another
//! `Transport` whose QUIC stream a `StreamLink` carries just as it carries TCP. A stream link
//! sends whole messages, so audio and control overtake video only between messages
//! (docs/ARCHITECTURE.md § Transports).

use std::ffi::OsStr;
use std::fmt;
use std::io::{self, BufWriter, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openloop_protocol::{
    AudioHeader, AudioPacket, DecodeError, MediaFrame, MediaFrameHeader, Message, StreamDecoder,
    USB_PORT, VideoFrame, VideoHeader, encode_audio_framed, encode_framed,
    encode_media_frame_framed, encode_video_framed,
};

use crate::stats::Window;

pub const SILENCE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
/// A headset that accepts nothing for this long has stalled; the link is dropped as lost.
pub const WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// How often the USB-network listener looks for its interface again.
const RESCAN: Duration = Duration::from_secs(1);
/// A write that blocks this long on the socket is counted as a stall: the headset or the
/// transport is not keeping up. A 500 KB keyframe takes about 2 ms over the adb tunnel.
pub const STALL: Duration = Duration::from_millis(5);

/// Moves the Mac's USB listeners off [`USB_PORT`], so tests and a second checkout never take the
/// port a real headset's `adb reverse` tunnel lands on, nor listen on its USB network.
pub const USB_PORT_VAR: &str = "OPENLOOP_USB_PORT";

/// The port the USB listeners bind: [`USB_PORT_VAR`] if set and non-empty, else [`USB_PORT`].
/// `0` lets the kernel pick a free port, which [`UsbTransport::port`] reports.
pub fn usb_port() -> io::Result<u16> {
    port_from(std::env::var_os(USB_PORT_VAR).as_deref())
}

fn port_from(value: Option<&OsStr>) -> io::Result<u16> {
    match value.filter(|v| !v.is_empty()) {
        None => Ok(USB_PORT),
        Some(v) => v.to_str().and_then(|s| s.parse().ok()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{USB_PORT_VAR}={v:?} is not a port"),
            )
        }),
    }
}

pub trait Link: Send + Sync {
    fn send(&self, message: &Message) -> io::Result<()>;
    /// Sends [`Message::Audio`] with its samples read in place.
    fn send_audio(&self, header: &AudioHeader, samples: &[i16]) -> io::Result<()> {
        self.send(&Message::Audio(AudioPacket {
            header: *header,
            samples: samples.to_vec(),
        }))
    }
    /// Sends [`Message::VideoFrame`] with its access unit read in place.
    fn send_video(&self, header: &VideoHeader, data: &[u8]) -> io::Result<()> {
        self.send(&Message::VideoFrame(VideoFrame {
            frame_index: header.frame_index,
            display_time_ns: header.display_time_ns,
            keyframe: header.keyframe,
            views: header.views,
            data: data.to_vec(),
        }))
    }
    /// Sends [`Message::MediaFrame`] with its piece of the access unit read in place.
    fn send_media_frame(&self, header: MediaFrameHeader, data: &[u8]) -> io::Result<()> {
        self.send(&Message::MediaFrame(MediaFrame {
            session: header.session,
            segment: header.segment,
            pts_us: header.pts_us,
            keyframe: header.keyframe,
            offset: header.offset,
            total: header.total,
            data: data.to_vec(),
        }))
    }
    /// Blocks for the next message; an error means the headset is gone.
    fn recv(&self) -> io::Result<Message>;
    fn shutdown(&self);
    /// What the link has carried, for telemetry; `None` for a link that does not count.
    fn traffic(&self) -> Option<Arc<Traffic>> {
        None
    }
}

/// What a message is, as [`Traffic`] counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carried {
    /// Everything but audio and video: control, clock pings, haptics, the app library.
    Urgent,
    Audio,
    /// Video frames, icons and the media library's listings, pictures and movie frames.
    Video,
}

impl Carried {
    pub const ALL: [Carried; 3] = [Carried::Urgent, Carried::Audio, Carried::Video];

    fn of(message: &Message) -> Carried {
        match message {
            Message::VideoFrame(_)
            | Message::AppIcon { .. }
            | Message::MediaListing(_)
            | Message::MediaPicture(_)
            | Message::MediaFrame(_) => Carried::Video,
            Message::Audio(_) => Carried::Audio,
            _ => Carried::Urgent,
        }
    }
}

/// One link's traffic, counted by its senders and its reader with relaxed atomics; a sampler
/// reads it off the link's threads (docs/ARCHITECTURE.md § Telemetry).
#[derive(Default)]
pub struct Traffic {
    sent_bytes: [AtomicU64; 3],
    sent_messages: [AtomicU64; 3],
    received_bytes: AtomicU64,
    /// Senders waiting for the link or writing to it now.
    queued: AtomicU64,
    queued_max: AtomicU64,
    stalls: AtomicU64,
    /// Time each sender waited for the link before writing.
    pub wait: Window,
    /// Time each write took on the socket.
    pub write: Window,
}

impl Traffic {
    pub fn sent_bytes(&self, carried: Carried) -> u64 {
        self.sent_bytes[carried as usize].load(Ordering::Relaxed)
    }

    pub fn sent_messages(&self, carried: Carried) -> u64 {
        self.sent_messages[carried as usize].load(Ordering::Relaxed)
    }

    pub fn received_bytes(&self) -> u64 {
        self.received_bytes.load(Ordering::Relaxed)
    }

    /// Writes that took longer than [`STALL`].
    pub fn stalls(&self) -> u64 {
        self.stalls.load(Ordering::Relaxed)
    }

    /// The most senders queued at once since the last call; it starts again from those queued
    /// now.
    pub fn take_queued_max(&self) -> u64 {
        let now = self.queued.load(Ordering::Relaxed);
        self.queued_max.swap(now, Ordering::Relaxed).max(now)
    }

    fn sent(&self, carried: Carried, bytes: usize) {
        self.sent_bytes[carried as usize].fetch_add(bytes as u64, Ordering::Relaxed);
        self.sent_messages[carried as usize].fetch_add(1, Ordering::Relaxed);
    }

    fn enqueue(&self) {
        let queued = self.queued.fetch_add(1, Ordering::Relaxed) + 1;
        self.queued_max.fetch_max(queued, Ordering::Relaxed);
    }

    fn dequeue(&self, waited: Duration, wrote: Duration) {
        self.queued.fetch_sub(1, Ordering::Relaxed);
        self.wait.record(waited.as_nanos() as i64);
        self.write.record(wrote.as_nanos() as i64);
        if wrote > STALL {
            self.stalls.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Which way a headset's link came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Adb,
    UsbNetwork,
    Wifi,
}

impl fmt::Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Route::Adb => "adb",
            Route::UsbNetwork => "USB networking",
            Route::Wifi => "Wi-Fi",
        })
    }
}

pub trait Transport: Send {
    /// Blocks until a headset connects.
    fn accept(&mut self) -> io::Result<Box<dyn Link>>;
    fn route(&self) -> Route;
}

/// USB over adb: the headset's `adb reverse` tunnel lands on this loopback listener.
pub struct UsbTransport {
    listener: TcpListener,
}

impl UsbTransport {
    pub fn bind() -> io::Result<Self> {
        Self::bind_port(usb_port()?)
    }

    pub fn bind_port(port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
        Ok(Self { listener })
    }

    pub fn port(&self) -> u16 {
        self.listener.local_addr().map_or(0, |a| a.port())
    }
}

impl Transport for UsbTransport {
    fn accept(&mut self) -> io::Result<Box<dyn Link>> {
        let (stream, _) = self.listener.accept()?;
        Ok(Box::new(StreamLink::new(stream)?))
    }

    fn route(&self) -> Route {
        Route::Adb
    }
}

/// A link-local address of this Mac and its interface's scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scoped {
    pub ip: Ipv6Addr,
    pub scope_id: u32,
}

/// Finds the Mac's end of the headset's USB network.
pub trait Interfaces: Send {
    /// The address the headset's USB network reaches, if one is up now. Called about once a
    /// second.
    fn find(&mut self) -> Option<Scoped>;
    /// What binding the address [`Interfaces::find`] gave came to.
    fn bound(&mut self, _result: Result<SocketAddrV6, &io::Error>) {}
}

/// USB networking: the headset connects to this Mac's own address on the headset's USB network
/// interface. Binding to that scoped address is the access control, since only that interface
/// reaches it. The interface comes and goes with the cable and the headset's consent, so the
/// listener follows it and `accept` never fails.
pub struct NcmTransport {
    port: u16,
    interfaces: Box<dyn Interfaces>,
    listener: Option<(Scoped, TcpListener)>,
}

impl NcmTransport {
    pub fn new(port: u16, interfaces: Box<dyn Interfaces>) -> Self {
        Self {
            port,
            interfaces,
            listener: None,
        }
    }

    fn follow(&mut self) {
        let want = self.interfaces.find();
        if self.listener.as_ref().map(|(at, _)| *at) != want {
            self.listener = None;
        }
        let (None, Some(at)) = (&self.listener, want) else {
            return;
        };
        let bound = TcpListener::bind(SocketAddrV6::new(at.ip, self.port, 0, at.scope_id))
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                match listener.local_addr()? {
                    SocketAddr::V6(addr) => Ok((listener, addr)),
                    SocketAddr::V4(_) => Err(io::ErrorKind::AddrNotAvailable.into()),
                }
            });
        // A fresh address cannot be bound while duplicate address detection still holds it
        // tentative (EADDRNOTAVAIL); the next turn tries again.
        match bound {
            Ok((listener, addr)) => {
                self.interfaces.bound(Ok(addr));
                self.listener = Some((at, listener));
            }
            Err(e) => self.interfaces.bound(Err(&e)),
        }
    }
}

impl Transport for NcmTransport {
    fn accept(&mut self) -> io::Result<Box<dyn Link>> {
        loop {
            self.follow();
            let Some((_, listener)) = &self.listener else {
                thread::sleep(RESCAN);
                continue;
            };
            match readable(listener, RESCAN) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => {
                    self.listener = None;
                    thread::sleep(RESCAN);
                    continue;
                }
            }
            let Ok((stream, _)) = listener.accept() else {
                continue;
            };
            // BSD hands an accepted socket the listener's O_NONBLOCK.
            if stream.set_nonblocking(false).is_err() {
                continue;
            }
            if let Ok(link) = StreamLink::new(stream) {
                return Ok(Box::new(link));
            }
        }
    }

    fn route(&self) -> Route {
        Route::UsbNetwork
    }
}

/// Waits up to `timeout` for a connection to accept; an error means the listener is broken.
fn readable(listener: &TcpListener, timeout: Duration) -> io::Result<bool> {
    let mut fd = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: one valid pollfd for the duration of the call.
    match unsafe { libc::poll(&mut fd, 1, ms) } {
        n if n < 0 => {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                Ok(false)
            } else {
                Err(e)
            }
        }
        0 => Ok(false),
        _ if fd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 => {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        _ => Ok(fd.revents & libc::POLLIN != 0),
    }
}

/// A lossless byte stream with length-prefixed messages. A video frame waits for every other
/// message already waiting to be written.
pub struct StreamLink {
    writer: Mutex<Outbox>,
    /// Senders of anything but video that are waiting for `writer`.
    urgent: AtomicUsize,
    urgent_done: Condvar,
    reader: Mutex<(Box<dyn Read + Send>, StreamDecoder)>,
    close: Box<dyn Fn() + Send + Sync>,
    traffic: Arc<Traffic>,
}

struct Outbox {
    stream: BufWriter<Box<dyn Write + Send>>,
    scratch: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Urgent,
    Video,
}

impl StreamLink {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nodelay(true)?;
        // A live peer is never silent this long (tracking or clock pongs flow constantly); a
        // dead one behind `adb reverse` may never close the socket, so silence ends the link.
        stream.set_read_timeout(Some(SILENCE_TIMEOUT))?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
        let control = stream.try_clone()?;
        Ok(Self::over(
            Box::new(stream.try_clone()?),
            Box::new(stream),
            Box::new(move || {
                let _ = control.shutdown(std::net::Shutdown::Both);
            }),
        ))
    }

    /// A link over any lossless byte stream. `reader` fails once the peer has been silent for
    /// [`SILENCE_TIMEOUT`] and `writer` once a write has waited [`WRITE_TIMEOUT`], as the socket
    /// [`StreamLink::new`] sets up does; `close` makes both fail at once, from any thread.
    pub fn over(
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        close: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            writer: Mutex::new(Outbox {
                stream: BufWriter::with_capacity(1 << 20, writer),
                scratch: Vec::new(),
            }),
            urgent: AtomicUsize::new(0),
            urgent_done: Condvar::new(),
            reader: Mutex::new((reader, StreamDecoder::default())),
            close,
            traffic: Arc::default(),
        }
    }

    fn outbox(&self, lane: Lane) -> MutexGuard<'_, Outbox> {
        match lane {
            Lane::Urgent => {
                self.urgent.fetch_add(1, Ordering::SeqCst);
                let outbox = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
                self.urgent.fetch_sub(1, Ordering::SeqCst);
                outbox
            }
            Lane::Video => {
                let mut outbox = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
                while self.urgent.load(Ordering::SeqCst) > 0 {
                    outbox = self
                        .urgent_done
                        .wait(outbox)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                outbox
            }
        }
    }

    /// Writes what `encode` frames into the outbox's scratch buffer, as one message.
    fn write(
        &self,
        lane: Lane,
        carried: Carried,
        encode: impl FnOnce(&mut Vec<u8>),
    ) -> io::Result<()> {
        self.traffic.enqueue();
        let asked = Instant::now();
        let mut outbox = self.outbox(lane);
        let got = Instant::now();
        let Outbox { stream, scratch } = &mut *outbox;
        scratch.clear();
        encode(scratch);
        let sent = stream.write_all(scratch).and_then(|()| stream.flush());
        if sent.is_ok() {
            self.traffic.sent(carried, scratch.len());
        }
        drop(outbox);
        let wrote = got.elapsed();
        self.traffic.dequeue(got - asked, wrote);
        if lane == Lane::Urgent {
            self.urgent_done.notify_all();
        }
        if sent.is_err() {
            // Part of a message may have gone out, so nothing after it would frame correctly.
            self.shutdown();
        }
        sent
    }
}

impl Link for StreamLink {
    fn send(&self, message: &Message) -> io::Result<()> {
        let carried = Carried::of(message);
        // An icon is bulk like a frame: it must not hold up poses and clock pings.
        let lane = match carried {
            Carried::Video => Lane::Video,
            Carried::Urgent | Carried::Audio => Lane::Urgent,
        };
        self.write(lane, carried, |out| encode_framed(message, out))
    }

    fn send_audio(&self, header: &AudioHeader, samples: &[i16]) -> io::Result<()> {
        self.write(Lane::Urgent, Carried::Audio, |out| {
            encode_audio_framed(header, samples, out)
        })
    }

    fn send_video(&self, header: &VideoHeader, data: &[u8]) -> io::Result<()> {
        self.write(Lane::Video, Carried::Video, |out| {
            encode_video_framed(header, data, out)
        })
    }

    fn send_media_frame(&self, header: MediaFrameHeader, data: &[u8]) -> io::Result<()> {
        self.write(Lane::Video, Carried::Video, |out| {
            encode_media_frame_framed(header, data, out)
        })
    }

    fn recv(&self) -> io::Result<Message> {
        let mut guard = self
            .reader
            .lock()
            .map_err(|_| io::Error::other("link poisoned"))?;
        let (stream, decoder) = &mut *guard;
        let mut buf = [0u8; 16 << 10];
        loop {
            match decoder.next_message() {
                Ok(Some(message)) => return Ok(message),
                Ok(None) => {}
                // Only a bad length loses the framing; any other bad message was consumed.
                Err(e @ DecodeError::TooLarge(_)) => {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}")));
                }
                Err(_) => continue,
            }
            let n = stream.read(&mut buf)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.traffic
                .received_bytes
                .fetch_add(n as u64, Ordering::Relaxed);
            decoder.push(&buf[..n]);
        }
    }

    fn shutdown(&self) {
        (self.close)();
    }

    fn traffic(&self) -> Option<Arc<Traffic>> {
        Some(self.traffic.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};

    #[test]
    fn usb_link_carries_messages_both_ways() {
        let mut transport = UsbTransport::bind_port(0).unwrap();
        let port = transport.port();
        let headset = thread::spawn(move || {
            let link = StreamLink::new(TcpStream::connect(("127.0.0.1", port)).unwrap()).unwrap();
            link.send(&Message::ClockPing { mac_ns: 5 }).unwrap();
            link.recv().unwrap()
        });
        let link = transport.accept().unwrap();
        assert_eq!(link.recv().unwrap(), Message::ClockPing { mac_ns: 5 });
        link.send(&Message::Recenter).unwrap();
        assert_eq!(headset.join().unwrap(), Message::Recenter);
    }

    #[test]
    fn a_link_counts_what_it_carries_by_kind() {
        let mut transport = UsbTransport::bind_port(0).unwrap();
        let port = transport.port();
        let headset = thread::spawn(move || {
            let link = StreamLink::new(TcpStream::connect(("127.0.0.1", port)).unwrap()).unwrap();
            link.send(&Message::ClockPing { mac_ns: 5 }).unwrap();
            (link.recv().unwrap(), link.recv().unwrap())
        });
        let link = transport.accept().unwrap();
        let traffic = link.traffic().unwrap();
        assert_eq!(link.recv().unwrap(), Message::ClockPing { mac_ns: 5 });
        assert_eq!(
            traffic.received_bytes(),
            4 + 9,
            "a length prefix and a ping"
        );
        link.send(&Message::Recenter).unwrap();
        link.send_video(&VideoHeader::default(), &[0; 100]).unwrap();
        headset.join().unwrap();
        assert_eq!(traffic.sent_messages(Carried::Urgent), 1);
        assert_eq!(traffic.sent_bytes(Carried::Urgent), 4 + 1);
        assert_eq!(traffic.sent_messages(Carried::Video), 1);
        assert!(traffic.sent_bytes(Carried::Video) > 100);
        assert_eq!(traffic.sent_messages(Carried::Audio), 0);
        assert_eq!(traffic.write.take().count, 2);
        assert_eq!(traffic.take_queued_max(), 1, "one sender at a time");
        assert_eq!(traffic.take_queued_max(), 0, "and none since");
    }

    #[test]
    fn audio_waiting_for_the_link_goes_before_video_waiting_for_it() {
        use openloop_protocol::{AudioFormat, AudioHeader, ClientTime, VideoFrame};
        use std::time::Duration;

        let transport = UsbTransport::bind_port(0).unwrap();
        let port = transport.port();
        let headset = thread::spawn(move || {
            let link = StreamLink::new(TcpStream::connect(("127.0.0.1", port)).unwrap()).unwrap();
            [link.recv().unwrap(), link.recv().unwrap()]
        });
        let link: Arc<StreamLink> = {
            let accepted = transport.listener.accept().unwrap().0;
            Arc::new(StreamLink::new(accepted).unwrap())
        };
        // A write in progress holds the link while a video frame and then a packet of sound
        // queue for it.
        let busy = link.writer.lock().unwrap();
        let video = {
            let link = link.clone();
            thread::spawn(move || {
                link.send(&Message::VideoFrame(VideoFrame {
                    frame_index: 1,
                    display_time_ns: 0,
                    keyframe: true,
                    views: Default::default(),
                    data: vec![0; 64 << 10],
                }))
            })
        };
        thread::sleep(Duration::from_millis(50));
        let header = AudioHeader {
            format: AudioFormat {
                stream: 1,
                sample_rate: 48_000,
                channels: 2,
            },
            sequence: 0,
            first_frame: 0,
            present_at: ClientTime(5),
        };
        let audio = {
            let link = link.clone();
            thread::spawn(move || link.send_audio(&header, &[1, 2, 3, 4]))
        };
        thread::sleep(Duration::from_millis(50));
        drop(busy);
        audio.join().unwrap().unwrap();
        video.join().unwrap().unwrap();
        let [first, second] = headset.join().unwrap();
        assert!(
            matches!(first, Message::Audio(ref a) if a.header == header && a.samples == [1, 2, 3, 4])
        );
        assert!(matches!(second, Message::VideoFrame(_)));
    }

    /// A finder driven by the test, reporting each bind it hears of.
    struct Scripted {
        want: Arc<Mutex<Option<Scoped>>>,
        bound: mpsc::Sender<Result<SocketAddrV6, io::ErrorKind>>,
    }

    impl Interfaces for Scripted {
        fn find(&mut self) -> Option<Scoped> {
            *self.want.lock().unwrap()
        }

        fn bound(&mut self, result: Result<SocketAddrV6, &io::Error>) {
            let _ = self.bound.send(result.map_err(io::Error::kind));
        }
    }

    struct Ncm {
        want: Arc<Mutex<Option<Scoped>>>,
        bound: mpsc::Receiver<Result<SocketAddrV6, io::ErrorKind>>,
        links: mpsc::Receiver<Box<dyn Link>>,
        accepting: thread::JoinHandle<()>,
    }

    /// An NCM transport accepting on its own thread from an address the test moves.
    fn ncm(first: Option<Scoped>) -> Ncm {
        let want = Arc::new(Mutex::new(first));
        let (bound_tx, bound) = mpsc::channel();
        let (links_tx, links) = mpsc::channel();
        let mut transport = NcmTransport::new(
            0,
            Box::new(Scripted {
                want: want.clone(),
                bound: bound_tx,
            }),
        );
        assert_eq!(transport.route(), Route::UsbNetwork);
        let accepting = thread::spawn(move || {
            while let Ok(link) = transport.accept() {
                if links_tx.send(link).is_err() {
                    return;
                }
            }
        });
        Ncm {
            want,
            bound,
            links,
            accepting,
        }
    }

    const WAIT: Duration = Duration::from_secs(5);

    fn ping_pong(ncm: &Ncm, at: SocketAddrV6) {
        let headset = StreamLink::new(TcpStream::connect(at).unwrap()).unwrap();
        headset.send(&Message::ClockPing { mac_ns: 7 }).unwrap();
        let link = ncm.links.recv_timeout(WAIT).unwrap();
        assert_eq!(link.recv().unwrap(), Message::ClockPing { mac_ns: 7 });
        link.send(&Message::Recenter).unwrap();
        assert_eq!(headset.recv().unwrap(), Message::Recenter);
    }

    const LOOPBACK: Scoped = Scoped {
        ip: Ipv6Addr::LOCALHOST,
        scope_id: 0,
    };

    #[test]
    fn ncm_link_carries_messages_over_ipv6_loopback() {
        let ncm = ncm(Some(LOOPBACK));
        let at = ncm.bound.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(*at.ip(), Ipv6Addr::LOCALHOST);
        ping_pong(&ncm, at);
    }

    #[cfg(target_os = "macos")]
    fn lo0() -> u32 {
        // SAFETY: a NUL-terminated name.
        let index = unsafe { libc::if_nametoindex(c"lo0".as_ptr()) };
        assert_ne!(index, 0);
        index
    }

    /// macOS gives lo0 the link-local fe80::1, so the scope is exercised as on a USB interface.
    #[cfg(target_os = "macos")]
    #[test]
    fn ncm_link_over_a_scoped_link_local_address() {
        let ncm = ncm(Some(Scoped {
            ip: Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1),
            scope_id: lo0(),
        }));
        let at = ncm.bound.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(at.scope_id(), lo0());
        ping_pong(&ncm, at);
    }

    #[test]
    fn ncm_transport_rebinds_when_its_address_moves_and_survives_gaps() {
        let ncm = ncm(Some(LOOPBACK));
        let first = ncm.bound.recv_timeout(WAIT).unwrap().unwrap();
        ping_pong(&ncm, first);

        *ncm.want.lock().unwrap() = None;
        let deadline = std::time::Instant::now() + WAIT;
        while TcpStream::connect(first).is_ok() {
            assert!(
                std::time::Instant::now() < deadline,
                "the listener outlived its address"
            );
            thread::sleep(Duration::from_millis(100));
        }
        thread::sleep(2 * RESCAN);
        assert!(!ncm.accepting.is_finished(), "accept gave up in the gap");
        // The probes that still got through.
        while ncm.links.try_recv().is_ok() {}

        *ncm.want.lock().unwrap() = Some(LOOPBACK);
        let second = ncm.bound.recv_timeout(WAIT).unwrap().unwrap();
        ping_pong(&ncm, second);
        assert!(!ncm.accepting.is_finished());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ncm_transport_retries_a_bind_that_fails() {
        let ncm = ncm(Some(Scoped {
            ip: Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0xdead, 0),
            scope_id: lo0(),
        }));
        assert_eq!(
            ncm.bound.recv_timeout(WAIT).unwrap(),
            Err(io::ErrorKind::AddrNotAvailable)
        );
        *ncm.want.lock().unwrap() = Some(Scoped {
            ip: Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1),
            scope_id: lo0(),
        });
        let at = loop {
            if let Ok(at) = ncm.bound.recv_timeout(WAIT).unwrap() {
                break at;
            }
        };
        ping_pong(&ncm, at);
    }

    #[test]
    fn the_port_override_wins_only_when_it_parses() {
        assert_eq!(port_from(None).unwrap(), USB_PORT);
        assert_eq!(port_from(Some(OsStr::new(""))).unwrap(), USB_PORT);
        assert_eq!(port_from(Some(OsStr::new("51234"))).unwrap(), 51234);
        for bad in ["port", "-1", "65536", " 51234"] {
            let err = port_from(Some(OsStr::new(bad))).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
    }
}
