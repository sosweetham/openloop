//! The link to `openloopd`. Over USB the client dials the Mac over USB networking once it is
//! up, and otherwise reaches it on loopback through `adb reverse`; without USB it dials, over
//! Wi-Fi, a Mac that has paired it. It keeps retrying, so launch order does not matter
//! (docs/ARCHITECTURE.md § Transports, § Wi-Fi). Audio goes from here straight into the
//! playout's ring, never through the main thread's once-per-frame drain. A stats thread of its
//! own sends the client's `ClientStats` once a second (§ Telemetry).

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openloop_playout::PacketWriter;
use openloop_protocol::{
    AudioPacketRef, ClientHello, ClientTime, DeviceProfile, MediaPicture, Message,
    PROTOCOL_VERSION, StreamDecoder, USB_PORT, WifiHost, decode, encode_framed,
};
use openloop_wifi::{Duplex, Key, Node, Options};

use crate::audio::Granted;
use crate::device;
use crate::library::{Library, Request, Requests, Shelf};
use crate::macs::{Mac, Macs};
use crate::multicast::MulticastLock;
use crate::pictures::{self, Picture};
use crate::route::{Foreground, LinkChoice, Peer, Route, STEADY};
use crate::stats::{AudioTotals, Counters, Device, Reporter};
use crate::usbnet::{self, Shared, UsbNet};

/// The Mac pings every 250 ms, so a link this quiet is gone; a pulled cable on USB networking
/// closes nothing. Matches the Mac's own silence timeout.
const SILENCE: Duration = Duration::from_secs(3);
/// The longest a send may block the thread calling it. The uplink is tens of kilobytes a
/// second, so the socket's buffer fills only once the Mac has stopped reading.
const SEND_STALL: Duration = Duration::from_millis(50);
const RETRY: Duration = Duration::from_millis(500);
const STATS_EVERY: Duration = Duration::from_secs(1);
/// The battery and the temperature change slowly, and each read is a few JNI calls.
const DEVICE_EVERY: Duration = Duration::from_secs(10);
/// A Mac on the local network answers within milliseconds; one silent this long is not there.
const DIAL_WITHIN: Duration = Duration::from_secs(2);

pub enum Event {
    Connected(Route),
    Message(Message),
    /// The app library changed; it is emptied before [`Event::Disconnected`].
    Library(Arc<Library>),
    /// A Mac on the Wi-Fi has not paired this headset.
    Unpaired,
    Disconnected,
    /// The answer to picture request `.0`, decoded off the network thread; `None` for none.
    Picture(u32, Option<Arc<Picture>>),
}

/// A link's byte stream: a TCP socket over USB, a QUIC stream over Wi-Fi.
struct Conn {
    reader: Box<dyn Read + Send>,
    writer: Box<dyn Write + Send>,
    /// Ends the link at once from any thread, so that a read or write blocked on it returns.
    close: Arc<dyn Fn() + Send + Sync>,
}

impl Conn {
    fn tcp(stream: TcpStream) -> io::Result<Conn> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(SILENCE))?;
        stream.set_write_timeout(Some(SEND_STALL))?;
        let reader = stream.try_clone()?;
        let control = stream.try_clone()?;
        Ok(Conn {
            reader: Box::new(reader),
            writer: Box::new(stream),
            close: Arc::new(move || {
                let _ = control.shutdown(Shutdown::Both);
            }),
        })
    }

    fn quic(duplex: Duplex) -> Conn {
        let Duplex {
            mut reader,
            mut writer,
            closer,
            ..
        } = duplex;
        reader.set_timeout(Some(SILENCE));
        writer.set_timeout(Some(SEND_STALL));
        Conn {
            reader: Box::new(reader),
            writer: Box::new(writer),
            close: Arc::new(move || closer.close()),
        }
    }
}

/// The link's sending end.
struct Writer {
    out: Box<dyn Write + Send>,
    close: Arc<dyn Fn() + Send + Sync>,
    route: Route,
    scratch: Vec<u8>,
}

type Slot = Mutex<Option<Writer>>;

fn lock(slot: &Slot) -> MutexGuard<'_, Option<Writer>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes `message` on the link, if there is one. Blocks for at most [`SEND_STALL`] of its own,
/// after waiting out any write already under way.
fn write(slot: &Slot, message: &Message) {
    let mut guard = lock(slot);
    let Some(Writer {
        out,
        close,
        scratch,
        ..
    }) = guard.as_mut()
    else {
        return;
    };
    scratch.clear();
    encode_framed(message, scratch);
    if out.write_all(scratch).is_err() {
        // A write the stall cut short left part of a message behind, so nothing after it
        // would frame; the link is ended on both sides instead.
        close();
        *guard = None;
    }
}

pub struct Net {
    writer: Arc<Slot>,
    requests: Arc<Requests>,
    /// Messages handed over by [`Net::post`], for a thread of their own to write.
    posts: Sender<Message>,
    pub events: Receiver<Event>,
    _usbnet: UsbNet,
}

/// The client clock on the wire: CLOCK_MONOTONIC, nanoseconds.
pub fn now_ns() -> i64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: valid out-pointer; CLOCK_MONOTONIC always exists.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1_000_000_000 + ts.tv_nsec
}

impl Net {
    /// `data` is the app's own storage, where Wi-Fi keeps its key and the Macs it knows; without
    /// it there is no Wi-Fi.
    pub fn start(
        profile: DeviceProfile,
        packets: PacketWriter,
        granted: Arc<Granted>,
        foreground: Arc<Foreground>,
        stats: Arc<Counters>,
        audio_totals: Box<dyn Fn() -> AudioTotals + Send>,
        data: Option<PathBuf>,
    ) -> Self {
        let choice = usbnet::link_choice();
        if choice != LinkChoice::Auto {
            log::info!("debug.openloop.link chooses {choice:?}");
        }
        let writer: Arc<Slot> = Arc::default();
        let kick = {
            let writer = writer.clone();
            Box::new(move || {
                if let Some(w) = &*lock(&writer)
                    && w.route != Route::UsbNetwork
                {
                    (w.close)();
                }
            })
        };
        let usbnet = UsbNet::start(choice, foreground, kick);
        let links = usbnet.shared();
        let (tx, events) = mpsc::channel();
        let pictures = {
            let tx = tx.clone();
            pictures::start(move |(request, picture)| {
                tx.send(Event::Picture(request, picture)).is_ok()
            })
        };
        let shared = writer.clone();
        let requests = Arc::new(Requests::default());
        let asked = requests.clone();
        {
            let (writer, stats) = (writer.clone(), stats.clone());
            thread::Builder::new()
                .name("openloop-stats".into())
                .spawn(move || report_stats(&writer, &stats, &*audio_totals))
                .expect("spawning the stats thread");
        }
        let (posts, posted) = mpsc::channel::<Message>();
        {
            let writer = writer.clone();
            thread::Builder::new()
                .name("openloop-post".into())
                .spawn(move || {
                    for message in posted {
                        write(&writer, &message);
                    }
                })
                .expect("spawning the post thread");
        }
        thread::Builder::new()
            .name("openloop-net".into())
            .spawn(move || {
                let mut wifi = data.filter(|_| choice.allows(Route::Wifi)).and_then(|dir| {
                    match Wifi::start(&dir) {
                        Ok(wifi) => Some(wifi),
                        Err(e) => {
                            log::warn!("no Wi-Fi: {e}");
                            None
                        }
                    }
                });
                let mut audio = AudioFeed {
                    packets,
                    playing: None,
                };
                let mut unreachable = None;
                let mut shelf = Shelf::default();
                loop {
                    if let Some(dialled) =
                        connect(choice, &links, &mut unreachable, wifi.as_mut(), &tx)
                    {
                        let Dialled {
                            conn,
                            route,
                            peer,
                            mac,
                        } = dialled;
                        // A reopened output can run at another rate; each link reports the
                        // current one.
                        let (audio_sample_rate, audio_channels) = granted.get();
                        let profile = DeviceProfile {
                            audio_sample_rate,
                            audio_channels,
                            ..profile.clone()
                        };
                        links.current.set(Some(route));
                        let started = Instant::now();
                        let mut link = Link {
                            writer: &shared,
                            events: &tx,
                            audio: &mut audio,
                            shelf: &mut shelf,
                            requests: &asked,
                            pictures: &pictures,
                            stats: &stats,
                            wifi: wifi.as_mut(),
                            connected: false,
                        };
                        let served = serve(conn, route, &profile, &mut link);
                        let connected = link.connected;
                        audio.end(ClientTime(now_ns()));
                        shelf.clear();
                        if tx.send(Event::Library(shelf.snapshot())).is_err() {
                            return;
                        }
                        links.current.set(None);
                        if let Some(peer) = peer {
                            links.ended(peer, started.elapsed());
                        }
                        if let (Some(wifi), Some(mac)) = (wifi.as_mut(), &mac) {
                            wifi.ended(mac, &served, started.elapsed(), &tx);
                        }
                        if served.is_err() && connected && tx.send(Event::Disconnected).is_err() {
                            return;
                        }
                        *lock(&shared) = None;
                    }
                    if !links.has_ready() {
                        thread::sleep(RETRY);
                    }
                }
            })
            .expect("spawning the network thread");
        Self {
            writer,
            requests,
            posts,
            events,
            _usbnet: usbnet,
        }
    }

    /// Hands a launch or stop to the network thread, which sends it after the next message from
    /// the Mac (at most a ping period away); never blocks.
    pub fn request(&self, request: Request) {
        self.requests.ask(request);
    }

    /// Has `message` sent by a thread of its own, in the order posted; never blocks, and drops
    /// it while no link is up. For the wearer's media, which the render thread asks for.
    pub fn post(&self, message: Message) {
        let _ = self.posts.send(message);
    }

    /// Blocks for at most [`SEND_STALL`] of its own, after waiting out any write the net or the
    /// stats thread has under way (a pong or a report, each bounded by [`SEND_STALL`]).
    pub fn send(&self, message: &Message) {
        write(&self.writer, message);
    }
}

/// Sends a `ClientStats` every [`STATS_EVERY`] while a link is up. A report is made every turn
/// whether or not one is, so each covers the second before it.
fn report_stats(writer: &Slot, counters: &Counters, audio: &dyn Fn() -> AudioTotals) {
    let mut reporter = Reporter::default();
    let mut device = Device::default();
    let mut device_read: Option<Instant> = None;
    let mut warned = false;
    loop {
        thread::sleep(STATS_EVERY);
        if device_read.is_none_or(|at| at.elapsed() >= DEVICE_EVERY) {
            device_read = Some(Instant::now());
            match device::read() {
                Ok(read) => device = read,
                Err(e) if !warned => {
                    warned = true;
                    log::warn!("cannot read the battery and thermal state: {e}");
                }
                Err(_) => {}
            }
        }
        let route = match lock(writer).as_ref().map(|w| w.route) {
            None => 0,
            Some(Route::Adb) => 1,
            Some(Route::UsbNetwork) => 2,
            Some(Route::Wifi) => 3,
        };
        let stats = reporter.report(now_ns(), counters, audio(), device, route);
        if route != 0 {
            write(writer, &Message::ClientStats(stats));
        }
    }
}

/// A link as it came up: the USB network it runs over, or the Mac it reached over Wi-Fi.
struct Dialled {
    conn: Conn,
    route: Route,
    peer: Option<Peer>,
    mac: Option<Mac>,
}

/// USB networking first once the Mac has been found there, then adb, then Wi-Fi, as `choice`
/// allows.
fn connect(
    choice: LinkChoice,
    links: &Shared,
    unreachable: &mut Option<Peer>,
    wifi: Option<&mut Wifi>,
    events: &Sender<Event>,
) -> Option<Dialled> {
    let usb = |stream: io::Result<TcpStream>, route, peer| {
        let conn = stream.and_then(Conn::tcp).ok()?;
        Some(Dialled {
            conn,
            route,
            peer,
            mac: None,
        })
    };
    let fallback = choice.allows(Route::Adb);
    if let Some((stream, peer)) = links.take_ready() {
        return usb(Ok(stream), Route::UsbNetwork, Some(peer));
    }
    if choice.allows(Route::UsbNetwork)
        && let Some(peer) = links.peer()
        && !(fallback && links.shaky(&peer))
    {
        match usbnet::dial(&peer) {
            Ok(stream) => {
                *unreachable = None;
                return usb(Ok(stream), Route::UsbNetwork, Some(peer));
            }
            Err(e) => {
                if *unreachable != Some(peer) {
                    log::warn!("cannot reach the Mac over USB networking ({e}); trying adb");
                    *unreachable = Some(peer);
                }
            }
        }
    }
    if fallback && let Ok(stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, USB_PORT)) {
        return usb(Ok(stream), Route::Adb, None);
    }
    let (conn, mac) = wifi.filter(|_| choice.allows(Route::Wifi))?.dial(events)?;
    Some(Dialled {
        conn,
        route: Route::Wifi,
        peer: None,
        mac: Some(mac),
    })
}

/// This headset's iroh node and the Macs it knows (docs/ARCHITECTURE.md § Wi-Fi).
struct Wifi {
    node: Node,
    macs: Macs,
    path: PathBuf,
    _multicast: Option<MulticastLock>,
    /// The Macs that failed and were said to, so each is said once until it links up.
    told: HashSet<[u8; 32]>,
}

impl Wifi {
    fn start(dir: &Path) -> io::Result<Wifi> {
        let secret = openloop_wifi::secret_in(&dir.join("wifi-key"))?;
        let multicast = MulticastLock::acquire()
            .inspect_err(|e| {
                log::warn!(
                    "no Wi-Fi multicast lock ({e}); a Mac is reached only at the addresses it \
                     gave over USB"
                );
            })
            .ok();
        let node = Node::start(Options {
            secret,
            port: None,
            allow: None,
            advertise: None,
            discover: true,
            loopback: false,
        })?;
        let path = dir.join("wifi-macs");
        let macs = Macs::parse(&fs::read_to_string(&path).unwrap_or_default());
        log::info!("Wi-Fi as {}", node.key());
        Ok(Wifi {
            node,
            macs,
            path,
            _multicast: multicast,
            told: HashSet::new(),
        })
    }

    /// Dials the next Mac to try, if any is due.
    fn dial(&mut self, events: &Sender<Event>) -> Option<(Conn, Mac)> {
        let now = Instant::now();
        let advertising: Vec<Mac> = self
            .node
            .found()
            .into_iter()
            .map(|found| Mac {
                key: found.key.0,
                name: found.name,
                addresses: found.addresses,
            })
            .collect();
        let mac = self.macs.next(&advertising, now)?;
        match self.node.dial(Key(mac.key), &mac.addresses, DIAL_WITHIN) {
            Ok(duplex) => Some((Conn::quic(duplex), mac)),
            Err(e) => {
                self.failed(&mac, &e, events);
                None
            }
        }
    }

    fn failed(&mut self, mac: &Mac, error: &io::Error, events: &Sender<Event>) {
        self.macs.failed(mac.key, Instant::now());
        let refused = error.kind() == io::ErrorKind::PermissionDenied;
        if refused {
            let _ = events.send(Event::Unpaired);
        }
        if self.told.insert(mac.key) {
            if refused {
                log::warn!(
                    "{} has not paired this headset: link it up over USB once, or run \
                     `openloopd wifi pair` there",
                    mac.label()
                );
            } else {
                log::info!("cannot reach {} over Wi-Fi ({error})", mac.label());
            }
        }
    }

    /// A Wi-Fi link to `mac` that ran `lasted` ended as `served` says.
    fn ended(
        &mut self,
        mac: &Mac,
        served: &io::Result<()>,
        lasted: Duration,
        events: &Sender<Event>,
    ) {
        match served {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied || lasted < STEADY => {
                self.failed(mac, e, events);
            }
            _ => {
                self.macs.linked(&mac.key);
                self.told.remove(&mac.key);
            }
        }
    }

    /// A Mac told the headset how to reach it over Wi-Fi.
    fn learned(&mut self, host: WifiHost) {
        let mac = Mac {
            key: host.key,
            addresses: host
                .addresses
                .iter()
                .filter_map(|a| a.parse().ok())
                .collect(),
            name: host.name,
        };
        let said = format!(
            "{} is reachable over Wi-Fi at {:?}",
            mac.label(),
            mac.addresses
        );
        if self.macs.learned(mac) {
            log::info!("{said}");
            let partial = self.path.with_extension("partial");
            let saved = fs::write(&partial, self.macs.text())
                .and_then(|()| fs::rename(&partial, &self.path));
            if let Err(e) = saved {
                log::warn!("cannot keep the Macs this headset knows over Wi-Fi: {e}");
            }
        }
    }
}

/// The network thread's end of the audio playout.
struct AudioFeed {
    packets: PacketWriter,
    /// One stream plays at a time.
    playing: Option<u16>,
}

impl AudioFeed {
    fn packet(&mut self, packet: &AudioPacketRef<'_>, arrived: ClientTime) {
        self.playing = Some(packet.header.format.stream);
        self.packets.push_ref(packet, arrived);
    }

    /// `AudioStart`: the new stream replaces whatever was playing, even one of the same id.
    fn start(&mut self, stream: u16, arrived: ClientTime) {
        self.end(arrived);
        self.playing = Some(stream);
    }

    fn stop(&mut self, stream: u16, arrived: ClientTime) {
        self.packets.push_stop(stream, arrived);
        if self.playing == Some(stream) {
            self.playing = None;
        }
    }

    /// Playout ends the stream after its last received frame instead of counting the silence
    /// that follows as dropouts.
    fn end(&mut self, arrived: ClientTime) {
        if let Some(stream) = self.playing.take() {
            self.packets.push_stop(stream, arrived);
        }
    }
}

/// What a link's network thread works with besides its stream.
struct Link<'a> {
    writer: &'a Slot,
    events: &'a Sender<Event>,
    audio: &'a mut AudioFeed,
    shelf: &'a mut Shelf,
    requests: &'a Requests,
    /// Decodes the Mac's pictures and hands them on as [`Event::Picture`]s.
    pictures: &'a Sender<MediaPicture>,
    stats: &'a Counters,
    wifi: Option<&'a mut Wifi>,
    /// Set once the Mac has answered, which a Mac refusing a Wi-Fi link never does.
    connected: bool,
}

fn serve(conn: Conn, route: Route, profile: &DeviceProfile, link: &mut Link<'_>) -> io::Result<()> {
    let Link {
        writer,
        events,
        audio,
        shelf,
        requests,
        pictures,
        stats,
        wifi,
        connected,
    } = link;
    // App ids belong to a link, so a request left from the last one means nothing on this one.
    requests.take();
    let Conn {
        mut reader,
        writer: mut out,
        close,
    } = conn;
    let mut hello = Vec::new();
    encode_framed(
        &Message::ClientHello(ClientHello {
            version: PROTOCOL_VERSION,
            profile: profile.clone(),
        }),
        &mut hello,
    );
    // Over USB this pairs the headset for Wi-Fi; over any route the Mac answers with where it
    // can be reached over Wi-Fi.
    if let Some(wifi) = wifi {
        encode_framed(
            &Message::PairWifi {
                key: wifi.node.key().0,
            },
            &mut hello,
        );
    }
    out.write_all(&hello)?;
    *lock(writer) = Some(Writer {
        out,
        close,
        route,
        scratch: Vec::with_capacity(4 << 10),
    });

    let mut decoder = StreamDecoder::default();
    let mut buf = vec![0u8; 256 << 10];
    let mut pong = Vec::new();
    let mut outgoing = Vec::new();
    let mut told_of_skips = false;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if !*connected {
            *connected = true;
            let _ = events.send(Event::Connected(route));
            log::info!(
                "connected to the Mac over {route}; audio {} Hz, {} channels",
                profile.audio_sample_rate,
                profile.audio_channels
            );
        }
        let arrived = ClientTime(now_ns());
        Counters::add(&stats.bytes_received, n as u64);
        decoder.push(&buf[..n]);
        while let Some(unit) = decoder
            .next_unit()
            .map_err(|e| io::Error::other(format!("{e:?}")))?
        {
            // Audio is read in place and copied into a ring slot, allocating nothing.
            let decoded = match AudioPacketRef::decode(unit) {
                Ok(Some(packet)) => {
                    audio.packet(&packet, arrived);
                    continue;
                }
                Ok(None) => decode(unit),
                Err(e) => Err(e),
            };
            let message = match decoded {
                Ok(Some(message)) => message,
                Ok(None) => {
                    if !told_of_skips {
                        log::info!(
                            "skipping messages of kinds this client does not know; the Mac is newer"
                        );
                        told_of_skips = true;
                    }
                    continue;
                }
                // The framing held, so the next message decodes.
                Err(e) => {
                    log::warn!("skipping a malformed message: {e:?}");
                    continue;
                }
            };
            match message {
                Message::ClockPing { mac_ns } => {
                    // Answered here, not on the render thread, so the round trip stays tight.
                    pong.clear();
                    encode_framed(
                        &Message::ClockPong {
                            mac_ns,
                            client_ns: now_ns(),
                        },
                        &mut pong,
                    );
                    if let Some(w) = lock(writer).as_mut() {
                        w.out.write_all(&pong)?;
                    }
                }
                Message::AudioStart(format) => audio.start(format.stream, arrived),
                Message::AudioStop { stream } => audio.stop(stream, arrived),
                Message::MediaPicture(picture) => {
                    let _ = pictures.send(picture);
                }
                Message::WifiHost(host) => {
                    if let Some(wifi) = wifi.as_mut() {
                        wifi.learned(host);
                    }
                }
                Message::Library(_) | Message::AppIcon { .. } | Message::AppNotice { .. } => {
                    if let Message::AppNotice { id, text } = &message {
                        log::warn!("the Mac on app {id}: {text}");
                    }
                    if shelf.apply(&message)
                        && events.send(Event::Library(shelf.snapshot())).is_err()
                    {
                        return Ok(());
                    }
                }
                message => {
                    if matches!(message, Message::StreamEnded) {
                        audio.end(arrived);
                    }
                    if matches!(message, Message::VideoFrame(_)) {
                        Counters::add(&stats.frames_received, 1);
                    }
                    if events.send(Event::Message(message)).is_err() {
                        return Ok(());
                    }
                }
            }
        }
        if let Some(request) = requests.take() {
            log::info!("asking the Mac: {request:?}");
            outgoing.clear();
            encode_framed(&request.message(), &mut outgoing);
            if let Some(w) = lock(writer).as_mut() {
                w.out.write_all(&outgoing)?;
            }
        }
    }
}
