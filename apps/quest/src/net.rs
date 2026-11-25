//! The link to `openloopd`. Over USB the client dials the Mac over USB networking once it is
//! up, and otherwise reaches it on loopback through `adb reverse`; it keeps retrying, so launch
//! order does not matter (docs/ARCHITECTURE.md § Transports). Audio goes from here straight
//! into the playout's ring, never through the main thread's once-per-frame drain. A stats thread
//! of its own sends the client's `ClientStats` once a second (§ Telemetry).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use openloop_playout::PacketWriter;
use openloop_protocol::{
    AudioPacketRef, ClientHello, ClientTime, DeviceProfile, Message, PROTOCOL_VERSION,
    StreamDecoder, USB_PORT, decode, encode_framed,
};

use crate::audio::Granted;
use crate::device;
use crate::library::{Library, Request, Requests, Shelf};
use crate::route::{Foreground, LinkChoice, Peer, Route};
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

pub enum Event {
    Connected(Route),
    Message(Message),
    /// The app library changed; it is emptied before [`Event::Disconnected`].
    Library(Arc<Library>),
    Disconnected,
}

/// The link's sending end.
struct Writer {
    stream: TcpStream,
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
        stream, scratch, ..
    }) = guard.as_mut()
    else {
        return;
    };
    scratch.clear();
    encode_framed(message, scratch);
    if stream.write_all(scratch).is_err() {
        // A write the stall cut short left part of a message behind, so nothing after it
        // would frame; the link is ended on both sides instead.
        let _ = stream.shutdown(Shutdown::Both);
        *guard = None;
    }
}

pub struct Net {
    writer: Arc<Slot>,
    requests: Arc<Requests>,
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
    pub fn start(
        profile: DeviceProfile,
        packets: PacketWriter,
        granted: Arc<Granted>,
        foreground: Arc<Foreground>,
        stats: Arc<Counters>,
        audio_totals: Box<dyn Fn() -> AudioTotals + Send>,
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
                    && w.route == Route::Adb
                {
                    let _ = w.stream.shutdown(Shutdown::Both);
                }
            })
        };
        let usbnet = UsbNet::start(choice, foreground, kick);
        let links = usbnet.shared();
        let (tx, events) = mpsc::channel();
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
        thread::Builder::new()
            .name("openloop-net".into())
            .spawn(move || {
                let mut audio = AudioFeed {
                    packets,
                    playing: None,
                };
                let mut unreachable = None;
                let mut shelf = Shelf::default();
                loop {
                    if let Some((stream, route, peer)) = connect(choice, &links, &mut unreachable) {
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
                            stats: &stats,
                        };
                        let served = serve(stream, route, &profile, &mut link);
                        audio.end(ClientTime(now_ns()));
                        shelf.clear();
                        if tx.send(Event::Library(shelf.snapshot())).is_err() {
                            return;
                        }
                        links.current.set(None);
                        if let Some(peer) = peer {
                            links.ended(peer, started.elapsed());
                        }
                        if served.is_err() && tx.send(Event::Disconnected).is_err() {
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
            events,
            _usbnet: usbnet,
        }
    }

    /// Hands a launch or stop to the network thread, which sends it after the next message from
    /// the Mac (at most a ping period away); never blocks.
    pub fn request(&self, request: Request) {
        self.requests.ask(request);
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
        };
        let stats = reporter.report(now_ns(), counters, audio(), device, route);
        if route != 0 {
            write(writer, &Message::ClientStats(stats));
        }
    }
}

/// USB networking first once the Mac has been found there, then adb, as `choice` allows; the
/// peer is the one a USB-networking link runs over.
fn connect(
    choice: LinkChoice,
    links: &Shared,
    unreachable: &mut Option<Peer>,
) -> Option<(TcpStream, Route, Option<Peer>)> {
    let fallback = choice.allows(Route::Adb);
    if let Some((stream, peer)) = links.take_ready() {
        return Some((stream, Route::UsbNetwork, Some(peer)));
    }
    if choice.allows(Route::UsbNetwork)
        && let Some(peer) = links.peer()
        && !(fallback && links.shaky(&peer))
    {
        match usbnet::dial(&peer) {
            Ok(stream) => {
                *unreachable = None;
                return Some((stream, Route::UsbNetwork, Some(peer)));
            }
            Err(e) => {
                if *unreachable != Some(peer) {
                    log::warn!("cannot reach the Mac over USB networking ({e}); trying adb");
                    *unreachable = Some(peer);
                }
            }
        }
    }
    if !fallback {
        return None;
    }
    TcpStream::connect((Ipv4Addr::LOCALHOST, USB_PORT))
        .ok()
        .map(|stream| (stream, Route::Adb, None))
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

/// What a link's network thread works with besides its socket.
struct Link<'a> {
    writer: &'a Slot,
    events: &'a Sender<Event>,
    audio: &'a mut AudioFeed,
    shelf: &'a mut Shelf,
    requests: &'a Requests,
    stats: &'a Counters,
}

fn serve(
    stream: TcpStream,
    route: Route,
    profile: &DeviceProfile,
    link: &mut Link<'_>,
) -> std::io::Result<()> {
    let Link {
        writer,
        events,
        audio,
        shelf,
        requests,
        stats,
    } = link;
    // App ids belong to a link, so a request left from the last one means nothing on this one.
    requests.take();
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(SILENCE))?;
    stream.set_write_timeout(Some(SEND_STALL))?;
    let mut reader = stream.try_clone()?;
    let mut hello = Vec::new();
    encode_framed(
        &Message::ClientHello(ClientHello {
            version: PROTOCOL_VERSION,
            profile: profile.clone(),
        }),
        &mut hello,
    );
    (&stream).write_all(&hello)?;
    *lock(writer) = Some(Writer {
        stream,
        route,
        scratch: Vec::with_capacity(4 << 10),
    });
    let _ = events.send(Event::Connected(route));
    log::info!(
        "connected to the Mac over {route}; audio {} Hz, {} channels",
        profile.audio_sample_rate,
        profile.audio_channels
    );

    let mut decoder = StreamDecoder::default();
    let mut buf = vec![0u8; 256 << 10];
    let mut pong = Vec::new();
    let mut outgoing = Vec::new();
    let mut told_of_skips = false;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let arrived = ClientTime(now_ns());
        Counters::add(&stats.bytes_received, n as u64);
        decoder.push(&buf[..n]);
        while let Some(unit) = decoder
            .next_unit()
            .map_err(|e| std::io::Error::other(format!("{e:?}")))?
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
                        w.stream.write_all(&pong)?;
                    }
                }
                Message::AudioStart(format) => audio.start(format.stream, arrived),
                Message::AudioStop { stream } => audio.stop(stream, arrived),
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
                w.stream.write_all(&outgoing)?;
            }
        }
    }
}
