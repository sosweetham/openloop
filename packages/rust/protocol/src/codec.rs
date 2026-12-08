use crate::message::*;

/// Upper bound on one framed message; anything larger is a corrupt stream.
const MAX_MESSAGE: usize = 64 << 20;

#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    /// A length prefix no real message has: the stream cannot be resynchronised.
    TooLarge(usize),
    InvalidString,
    /// Fields outside what the protocol allows, such as audio with no channels.
    Malformed,
}

mod kind {
    pub const CLIENT_HELLO: u8 = 1;
    pub const SERVER_HELLO: u8 = 2;
    pub const TRACKING: u8 = 3;
    pub const CLOCK_PING: u8 = 4;
    pub const CLOCK_PONG: u8 = 5;
    pub const VIDEO_FRAME: u8 = 6;
    pub const RECENTER: u8 = 7;
    pub const HAPTICS: u8 = 8;
    pub const KEYFRAME_REQUEST: u8 = 9;
    pub const INPUT_FOCUS: u8 = 10;
    pub const STREAM_ENDED: u8 = 11;
    pub const AUDIO_START: u8 = 12;
    pub const AUDIO: u8 = 13;
    pub const AUDIO_STOP: u8 = 14;
    pub const LIBRARY: u8 = 15;
    pub const APP_ICON: u8 = 16;
    pub const LAUNCH_APP: u8 = 17;
    pub const STOP_APP: u8 = 18;
    pub const APP_NOTICE: u8 = 19;
    pub const CLIENT_STATS: u8 = 20;
    pub const BROWSE_MEDIA: u8 = 21;
    pub const MEDIA_LISTING: u8 = 22;
    pub const FETCH_PICTURE: u8 = 23;
    pub const MEDIA_PICTURE: u8 = 24;
    pub const PLAY_MEDIA: u8 = 25;
    pub const CONTROL_MEDIA: u8 = 26;
    pub const MEDIA_STARTED: u8 = 27;
    pub const MEDIA_FRAME: u8 = 28;
    pub const MEDIA_CLOCK: u8 = 29;
    pub const MEDIA_CUE: u8 = 30;
    pub const MEDIA_ENDED: u8 = 31;
    pub const PAIR_WIFI: u8 = 32;
    pub const WIFI_HOST: u8 = 33;
    pub const MEDIA_TRACKS: u8 = 34;
    pub const CHOOSE_TRACKS: u8 = 35;
    pub const MEDIA_IMAGE_CUE: u8 = 36;
    pub const MEDIA_VIDEO: u8 = 37;
    pub const SET_MEDIA_QUALITY: u8 = 38;
    pub const MEDIA_HEALTH: u8 = 39;
    pub const HOST: u8 = 40;
}

/// The most pictures one [`MediaImageCue`] has.
const MAX_CUE_RECTS: usize = 64;

mod control {
    pub const PAUSE: u8 = 1;
    pub const RESUME: u8 = 2;
    pub const SEEK: u8 = 3;
    pub const NEXT: u8 = 4;
    pub const PREVIOUS: u8 = 5;
    pub const STOP: u8 = 6;
}

/// Appends `message` as `[kind][payload]`, the unit a datagram link would send.
pub fn encode(message: &Message, out: &mut Vec<u8>) {
    Writer(out).message(message);
}

/// Appends `message` with a little-endian `u32` length prefix, for stream links.
pub fn encode_framed(message: &Message, out: &mut Vec<u8>) {
    framed(out, |w| w.message(message));
}

/// [`encode_framed`] for an audio packet whose samples stay in the sender's own buffer.
pub fn encode_audio_framed(header: &AudioHeader, samples: &[i16], out: &mut Vec<u8>) {
    framed(out, |w| w.audio(header, samples));
}

/// [`encode_framed`] for a video frame whose access unit stays in the sender's own buffer.
pub fn encode_video_framed(header: &VideoHeader, data: &[u8], out: &mut Vec<u8>) {
    framed(out, |w| w.video(header, data));
}

fn framed(out: &mut Vec<u8>, body: impl FnOnce(&mut Writer<'_>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    body(&mut Writer(out));
    let len = (out.len() - start - 4) as u32;
    out[start..start + 4].copy_from_slice(&len.to_le_bytes());
}

/// Everything in a [`MediaFrame`] but its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaFrameHeader {
    pub session: u32,
    pub segment: u32,
    pub pts_us: i64,
    pub keyframe: bool,
    pub offset: u32,
    pub total: u32,
}

/// [`encode_framed`] for a piece of a media access unit that stays in the sender's own buffer.
pub fn encode_media_frame_framed(header: MediaFrameHeader, data: &[u8], out: &mut Vec<u8>) {
    framed(out, |w| w.media_frame(header, data));
}

/// Decodes one `[kind][payload]` unit. `Ok(None)` is a kind this build does not know, which the
/// receiver skips.
pub fn decode(bytes: &[u8]) -> Result<Option<Message>, DecodeError> {
    let r = &mut Reader(bytes);
    Ok(Some(match r.u8()? {
        kind::CLIENT_HELLO => {
            let version = r.u16()?;
            let name = r.str()?;
            let eye_width = r.u32()?;
            let eye_height = r.u32()?;
            let rates = (0..r.u32()?).map(|_| r.f32()).collect::<Result<_, _>>()?;
            Message::ClientHello(ClientHello {
                version,
                profile: DeviceProfile {
                    name,
                    eye_width,
                    eye_height,
                    refresh_rates: rates,
                    refresh_rate: r.f32()?,
                    interaction_profile: r.str()?,
                    supports_hevc: r.bool()?,
                    audio_sample_rate: r.appended(Reader::u32)?,
                    audio_channels: r.appended(Reader::u8)?,
                    video_decoders: r.appended(Reader::video_decoders)?,
                    hdr: r.appended(Reader::u8)?,
                },
            })
        }
        kind::SERVER_HELLO => Message::ServerHello(ServerHello {
            version: r.u16()?,
            video_width: r.u32()?,
            video_height: r.u32()?,
        }),
        kind::TRACKING => Message::Tracking(Box::new(Tracking {
            sample_time_ns: r.i64()?,
            head: r.pose()?,
            head_velocity: r.velocity()?,
            views: [r.view()?, r.view()?],
            controllers: [r.controller()?, r.controller()?],
        })),
        kind::CLOCK_PING => Message::ClockPing { mac_ns: r.i64()? },
        kind::CLOCK_PONG => Message::ClockPong {
            mac_ns: r.i64()?,
            client_ns: r.i64()?,
        },
        kind::VIDEO_FRAME => {
            let frame_index = r.u64()?;
            let display_time_ns = r.i64()?;
            let keyframe = r.bool()?;
            let views = [r.view()?, r.view()?];
            let len = r.u32()? as usize;
            Message::VideoFrame(VideoFrame {
                frame_index,
                display_time_ns,
                keyframe,
                views,
                data: r.take(len)?.to_vec(),
            })
        }
        kind::RECENTER => Message::Recenter,
        kind::HAPTICS => Message::Haptics(Haptics {
            hand: r.u8()?,
            amplitude: r.f32()?,
            duration_ns: r.i64()?,
            frequency: r.f32()?,
        }),
        kind::KEYFRAME_REQUEST => Message::KeyframeRequest,
        kind::INPUT_FOCUS => Message::InputFocus { focused: r.bool()? },
        kind::STREAM_ENDED => Message::StreamEnded,
        kind::AUDIO_START => Message::AudioStart(r.audio_format()?),
        kind::AUDIO => Message::Audio(r.audio()?.to_packet()),
        kind::AUDIO_STOP => Message::AudioStop { stream: r.u16()? },
        kind::LIBRARY => Message::Library(r.library()?),
        kind::APP_ICON => {
            let id = r.u32()?;
            let size = r.u16()?;
            if size == 0 || size > MAX_ICON_SIZE {
                return Err(DecodeError::Malformed);
            }
            let rgba = r.take(usize::from(size) * usize::from(size) * 4)?.to_vec();
            Message::AppIcon { id, size, rgba }
        }
        kind::LAUNCH_APP => Message::LaunchApp { id: r.u32()? },
        kind::STOP_APP => Message::StopApp { id: r.u32()? },
        kind::APP_NOTICE => Message::AppNotice {
            id: r.u32()?,
            text: r.str()?,
        },
        kind::CLIENT_STATS => Message::ClientStats(r.client_stats()?),
        kind::BROWSE_MEDIA => Message::BrowseMedia {
            request: r.u32()?,
            path: r.str()?,
        },
        kind::MEDIA_LISTING => Message::MediaListing(r.media_listing()?),
        kind::FETCH_PICTURE => Message::FetchPicture {
            request: r.u32()?,
            path: r.str()?,
            size: r.u16()?,
        },
        kind::MEDIA_PICTURE => {
            let request = r.u32()?;
            let len = r.u32()? as usize;
            if len > MAX_PICTURE_BYTES {
                return Err(DecodeError::Malformed);
            }
            Message::MediaPicture(MediaPicture {
                request,
                jpeg: r.take(len)?.to_vec(),
                note: r.str()?,
            })
        }
        kind::PLAY_MEDIA => Message::PlayMedia {
            path: r.str()?,
            start_ms: r.u64()?,
            prefs: r.appended(Reader::media_prefs)?,
        },
        kind::CONTROL_MEDIA => {
            let session = r.u32()?;
            let action = r.u8()?;
            let position_ms = r.u64()?;
            let control = match action {
                control::PAUSE => MediaControl::Pause,
                control::RESUME => MediaControl::Resume,
                control::SEEK => MediaControl::Seek { position_ms },
                control::NEXT => MediaControl::Next,
                control::PREVIOUS => MediaControl::Previous,
                control::STOP => MediaControl::Stop,
                _ => return Err(DecodeError::Malformed),
            };
            Message::ControlMedia { session, control }
        }
        kind::MEDIA_STARTED => Message::MediaStarted(r.media_started()?),
        kind::MEDIA_FRAME => {
            let session = r.u32()?;
            let segment = r.u32()?;
            let pts_us = r.i64()?;
            let keyframe = r.bool()?;
            let offset = r.u32()?;
            let total = r.u32()?;
            let len = r.u32()? as usize;
            if len > MAX_MEDIA_CHUNK || offset > total || len > (total - offset) as usize {
                return Err(DecodeError::Malformed);
            }
            Message::MediaFrame(MediaFrame {
                session,
                segment,
                pts_us,
                keyframe,
                offset,
                total,
                data: r.take(len)?.to_vec(),
            })
        }
        kind::MEDIA_CLOCK => Message::MediaClock(MediaClock {
            session: r.u32()?,
            segment: r.u32()?,
            position_us: r.i64()?,
            at: ClientTime(r.i64()?),
            paused: r.bool()?,
        }),
        kind::MEDIA_CUE => Message::MediaCue(MediaCue {
            session: r.u32()?,
            segment: r.u32()?,
            start_us: r.i64()?,
            end_us: r.i64()?,
            text: r.str()?,
        }),
        kind::MEDIA_ENDED => Message::MediaEnded {
            session: r.u32()?,
            note: r.str()?,
        },
        kind::PAIR_WIFI => Message::PairWifi { key: r.array()? },
        kind::WIFI_HOST => Message::WifiHost(r.wifi_host()?),
        kind::MEDIA_TRACKS => Message::MediaTracks(r.media_tracks()?),
        kind::CHOOSE_TRACKS => Message::ChooseTracks {
            session: r.u32()?,
            choice: r.track_choice()?,
        },
        kind::MEDIA_IMAGE_CUE => Message::MediaImageCue(r.media_image_cue()?),
        kind::MEDIA_VIDEO => Message::MediaVideo(MediaVideo {
            session: r.u32()?,
            segment: r.u32()?,
            format: r.video_format()?,
            info: r.video_info()?,
        }),
        kind::SET_MEDIA_QUALITY => Message::SetMediaQuality {
            session: r.u32()?,
            quality: r.stream_quality()?,
        },
        kind::MEDIA_HEALTH => Message::MediaHealth(r.media_health()?),
        kind::HOST => Message::Host {
            system: HostSystem::from_code(r.u8()?),
        },
        _ => return Ok(None),
    }))
}

/// An [`AudioPacket`] read in place from the bytes it arrived in, so a receiver can copy its
/// samples into storage of its own without allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioPacketRef<'a> {
    pub header: AudioHeader,
    /// Little-endian `i16`s, whole frames.
    pcm: &'a [u8],
}

impl<'a> AudioPacketRef<'a> {
    /// The audio packet in `unit`, a `[kind][payload]` as [`StreamDecoder::next_unit`] yields
    /// it or a datagram carries it; `Ok(None)` for any other kind.
    pub fn decode(unit: &'a [u8]) -> Result<Option<Self>, DecodeError> {
        let r = &mut Reader(unit);
        if r.u8()? != kind::AUDIO {
            return Ok(None);
        }
        r.audio().map(Some)
    }

    pub fn frames(&self) -> usize {
        self.pcm.len() / 2 / usize::from(self.header.format.channels)
    }

    /// Interleaved, `header.format.channels` per frame.
    pub fn samples(&self) -> impl ExactSizeIterator<Item = i16> + use<'a> {
        let pcm: &'a [u8] = self.pcm;
        pcm.as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
    }

    pub fn to_packet(&self) -> AudioPacket {
        AudioPacket {
            header: self.header,
            samples: self.samples().collect(),
        }
    }
}

/// Reassembles length-prefixed units from arbitrary stream reads. Its buffer grows to fit the
/// largest message and is then reused, so a steady stream allocates nothing here.
#[derive(Default)]
pub struct StreamDecoder {
    buffer: Vec<u8>,
    /// Where the first unread unit starts in `buffer`.
    start: usize,
    skipped: u64,
}

impl StreamDecoder {
    pub fn push(&mut self, bytes: &[u8]) {
        // Consumed units are dropped here, once per read, rather than once per unit.
        if self.start > 0 {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
        self.buffer.extend_from_slice(bytes);
    }

    /// The next complete unit, still encoded as `[kind][payload]`; `Ok(None)` if more bytes are
    /// needed. A receiver that must not allocate reads audio out of it with
    /// [`AudioPacketRef::decode`] and everything else with [`decode`]. The only error is
    /// [`DecodeError::TooLarge`], after which the stream cannot be resynchronised.
    pub fn next_unit(&mut self) -> Result<Option<&[u8]>, DecodeError> {
        let unread = &self.buffer[self.start..];
        let Some(prefix) = unread.first_chunk::<4>() else {
            return Ok(None);
        };
        let len = u32::from_le_bytes(*prefix) as usize;
        if len > MAX_MESSAGE {
            return Err(DecodeError::TooLarge(len));
        }
        if unread.len() < 4 + len {
            return Ok(None);
        }
        let unit = self.start + 4..self.start + 4 + len;
        self.start = unit.end;
        Ok(Some(&self.buffer[unit]))
    }

    /// The next complete message, `Ok(None)` if more bytes are needed. Messages of unknown kinds
    /// are skipped. After any error but [`DecodeError::TooLarge`] the bad message is consumed,
    /// so decoding can go on with the next one.
    pub fn next_message(&mut self) -> Result<Option<Message>, DecodeError> {
        while let Some(unit) = self.next_unit()? {
            match decode(unit)? {
                Some(message) => return Ok(Some(message)),
                None => self.skipped += 1,
            }
        }
        Ok(None)
    }

    /// Messages [`StreamDecoder::next_message`] skipped because this build does not know their
    /// kind.
    pub fn skipped(&self) -> u64 {
        self.skipped
    }
}

impl MediaListing {
    /// How many of the entries, from the first, one listing carries: at most
    /// [`MAX_MEDIA_ENTRIES`], together at most [`MAX_MEDIA_LISTING_BYTES`]. The encoder drops the
    /// rest; a sender that cuts to this first can tell the wearer so in `note`.
    pub fn sendable(&self) -> usize {
        let mut bytes = 0;
        self.entries
            .iter()
            .take(MAX_MEDIA_ENTRIES)
            .take_while(|e| {
                bytes += 4 + e.name.len() + 4 + e.path.len() + 1 + 8;
                bytes <= MAX_MEDIA_LISTING_BYTES
            })
            .count()
    }
}

struct Writer<'a>(&'a mut Vec<u8>);

impl Writer<'_> {
    fn message(&mut self, message: &Message) {
        match message {
            Message::ClientHello(h) => {
                self.u8(kind::CLIENT_HELLO);
                self.u16(h.version);
                let p = &h.profile;
                self.str(&p.name);
                self.u32(p.eye_width);
                self.u32(p.eye_height);
                self.u32(p.refresh_rates.len() as u32);
                p.refresh_rates.iter().for_each(|r| self.f32(*r));
                self.f32(p.refresh_rate);
                self.str(&p.interaction_profile);
                self.bool(p.supports_hevc);
                self.u32(p.audio_sample_rate);
                self.u8(p.audio_channels);
                let decoders = &p.video_decoders[..p.video_decoders.len().min(MAX_VIDEO_DECODERS)];
                self.u32(decoders.len() as u32);
                decoders.iter().for_each(|d| self.video_decoder(d));
                self.u8(p.hdr);
            }
            Message::ServerHello(h) => {
                self.u8(kind::SERVER_HELLO);
                self.u16(h.version);
                self.u32(h.video_width);
                self.u32(h.video_height);
            }
            Message::Tracking(t) => {
                self.u8(kind::TRACKING);
                self.i64(t.sample_time_ns);
                self.pose(&t.head);
                self.velocity(&t.head_velocity);
                t.views.iter().for_each(|v| self.view(v));
                t.controllers.iter().for_each(|c| self.controller(c));
            }
            Message::ClockPing { mac_ns } => {
                self.u8(kind::CLOCK_PING);
                self.i64(*mac_ns);
            }
            Message::ClockPong { mac_ns, client_ns } => {
                self.u8(kind::CLOCK_PONG);
                self.i64(*mac_ns);
                self.i64(*client_ns);
            }
            Message::VideoFrame(f) => self.video(
                &VideoHeader {
                    frame_index: f.frame_index,
                    display_time_ns: f.display_time_ns,
                    keyframe: f.keyframe,
                    views: f.views,
                },
                &f.data,
            ),
            Message::Recenter => self.u8(kind::RECENTER),
            Message::Haptics(h) => {
                self.u8(kind::HAPTICS);
                self.u8(h.hand);
                self.f32(h.amplitude);
                self.i64(h.duration_ns);
                self.f32(h.frequency);
            }
            Message::KeyframeRequest => self.u8(kind::KEYFRAME_REQUEST),
            Message::InputFocus { focused } => {
                self.u8(kind::INPUT_FOCUS);
                self.bool(*focused);
            }
            Message::StreamEnded => self.u8(kind::STREAM_ENDED),
            Message::AudioStart(format) => {
                self.u8(kind::AUDIO_START);
                self.audio_format(format);
            }
            Message::Audio(a) => self.audio(&a.header, &a.samples),
            Message::AudioStop { stream } => {
                self.u8(kind::AUDIO_STOP);
                self.u16(*stream);
            }
            Message::Library(apps) => {
                self.u8(kind::LIBRARY);
                let apps = &apps[..apps.len().min(MAX_LIBRARY_APPS)];
                self.u16(apps.len() as u16);
                for app in apps {
                    self.u32(app.id);
                    self.str(&app.name);
                    self.bool(app.running);
                    self.bool(app.in_front);
                }
            }
            Message::AppIcon { id, size, rgba } => {
                self.u8(kind::APP_ICON);
                self.u32(*id);
                self.u16(*size);
                // A short buffer is padded transparent, a long one cut, so the payload always
                // has the length `size` promises.
                let want = usize::from(*size) * usize::from(*size) * 4;
                let have = rgba.len().min(want);
                self.0.extend_from_slice(&rgba[..have]);
                self.0.resize(self.0.len() + (want - have), 0);
            }
            Message::LaunchApp { id } => {
                self.u8(kind::LAUNCH_APP);
                self.u32(*id);
            }
            Message::StopApp { id } => {
                self.u8(kind::STOP_APP);
                self.u32(*id);
            }
            Message::AppNotice { id, text } => {
                self.u8(kind::APP_NOTICE);
                self.u32(*id);
                self.str(text);
            }
            Message::ClientStats(s) => {
                self.u8(kind::CLIENT_STATS);
                self.i64(s.at.0);
                self.i64(s.interval_ns);
                for count in [
                    s.frames_received,
                    s.frames_decoded,
                    s.frames_displayed,
                    s.frames_skipped,
                    s.frames_late,
                ] {
                    self.u32(count);
                }
                for ms in [
                    s.decode_ms_mean,
                    s.decode_ms_max,
                    s.lateness_ms_mean,
                    s.lateness_ms_max,
                ] {
                    self.f32(ms);
                }
                self.u32(s.decode_queue_max);
                self.u64(s.bytes_received);
                self.u32(s.render_frames);
                for ms in [
                    s.display_period_ms,
                    s.frame_interval_ms_mean,
                    s.frame_interval_ms_max,
                ] {
                    self.f32(ms);
                }
                for count in [
                    s.frames_missed,
                    s.audio_packets,
                    s.audio_late,
                    s.audio_lost,
                    s.audio_dropouts,
                    s.audio_underruns,
                ] {
                    self.u32(count);
                }
                self.f32(s.audio_buffered_ms);
                for byte in [s.battery_percent, s.charging, s.thermal_status, s.route] {
                    self.u8(byte);
                }
            }
            Message::BrowseMedia { request, path } => {
                self.u8(kind::BROWSE_MEDIA);
                self.u32(*request);
                self.str(path);
            }
            Message::MediaListing(l) => {
                self.u8(kind::MEDIA_LISTING);
                self.u32(l.request);
                self.str(&l.path);
                self.str(&l.title);
                self.str(&l.parent);
                let entries = &l.entries[..l.sendable()];
                self.u32(entries.len() as u32);
                for e in entries {
                    self.str(&e.name);
                    self.str(&e.path);
                    self.u8(e.kind.code());
                    self.u64(e.size);
                }
                self.str(&l.note);
            }
            Message::FetchPicture {
                request,
                path,
                size,
            } => {
                self.u8(kind::FETCH_PICTURE);
                self.u32(*request);
                self.str(path);
                self.u16(*size);
            }
            Message::MediaPicture(p) => {
                self.u8(kind::MEDIA_PICTURE);
                self.u32(p.request);
                // A picture past the limit would be refused whole; it goes as none instead.
                let jpeg: &[u8] = if p.jpeg.len() > MAX_PICTURE_BYTES {
                    &[]
                } else {
                    &p.jpeg
                };
                self.u32(jpeg.len() as u32);
                self.0.extend_from_slice(jpeg);
                self.str(&p.note);
            }
            Message::PlayMedia {
                path,
                start_ms,
                prefs,
            } => {
                self.u8(kind::PLAY_MEDIA);
                self.str(path);
                self.u64(*start_ms);
                self.media_prefs(prefs);
            }
            Message::ControlMedia { session, control } => {
                self.u8(kind::CONTROL_MEDIA);
                self.u32(*session);
                let (action, position_ms) = match *control {
                    MediaControl::Pause => (control::PAUSE, 0),
                    MediaControl::Resume => (control::RESUME, 0),
                    MediaControl::Seek { position_ms } => (control::SEEK, position_ms),
                    MediaControl::Next => (control::NEXT, 0),
                    MediaControl::Previous => (control::PREVIOUS, 0),
                    MediaControl::Stop => (control::STOP, 0),
                };
                self.u8(action);
                self.u64(position_ms);
            }
            Message::MediaStarted(m) => {
                self.u8(kind::MEDIA_STARTED);
                self.u32(m.session);
                self.str(&m.path);
                self.str(&m.title);
                self.str(&m.artist);
                self.str(&m.album);
                self.u64(m.duration_ms);
                self.bool(m.video.is_some());
                if let Some(v) = &m.video {
                    self.video_format(v);
                }
                self.u16(m.track);
                self.u16(m.tracks);
                self.video_info(&m.video_info);
            }
            Message::MediaFrame(f) => self.media_frame(
                MediaFrameHeader {
                    session: f.session,
                    segment: f.segment,
                    pts_us: f.pts_us,
                    keyframe: f.keyframe,
                    offset: f.offset,
                    total: f.total,
                },
                &f.data,
            ),
            Message::MediaClock(c) => {
                self.u8(kind::MEDIA_CLOCK);
                self.u32(c.session);
                self.u32(c.segment);
                self.i64(c.position_us);
                self.i64(c.at.0);
                self.bool(c.paused);
            }
            Message::MediaCue(c) => {
                self.u8(kind::MEDIA_CUE);
                self.u32(c.session);
                self.u32(c.segment);
                self.i64(c.start_us);
                self.i64(c.end_us);
                self.str(&c.text);
            }
            Message::MediaEnded { session, note } => {
                self.u8(kind::MEDIA_ENDED);
                self.u32(*session);
                self.str(note);
            }
            Message::PairWifi { key } => {
                self.u8(kind::PAIR_WIFI);
                self.0.extend_from_slice(key);
            }
            Message::WifiHost(h) => {
                self.u8(kind::WIFI_HOST);
                self.0.extend_from_slice(&h.key);
                self.str(&h.name);
                let addresses = &h.addresses[..h.addresses.len().min(MAX_WIFI_ADDRESSES)];
                self.u16(addresses.len() as u16);
                addresses.iter().for_each(|a| self.str(a));
            }
            Message::MediaTracks(t) => {
                self.u8(kind::MEDIA_TRACKS);
                self.u32(t.session);
                for list in [&t.audio, &t.subtitles] {
                    let list = &list[..list.len().min(MAX_MEDIA_TRACKS)];
                    self.u32(list.len() as u32);
                    list.iter().for_each(|track| self.media_track(track));
                }
                self.track_choice(&t.chosen);
                self.str(&t.note);
            }
            Message::ChooseTracks { session, choice } => {
                self.u8(kind::CHOOSE_TRACKS);
                self.u32(*session);
                self.track_choice(choice);
            }
            Message::MediaImageCue(c) => {
                self.u8(kind::MEDIA_IMAGE_CUE);
                self.u32(c.session);
                self.u32(c.segment);
                self.i64(c.start_us);
                self.i64(c.end_us);
                self.u16(c.canvas_width);
                self.u16(c.canvas_height);
                let palette = &c.palette[..c.palette.len().min(MAX_CUE_PALETTE)];
                self.u32(palette.len() as u32);
                palette.iter().for_each(|p| self.0.extend_from_slice(p));
                // A cue past the limits goes as a clear one rather than one the client refuses.
                let bytes: usize = c.rects.iter().map(|r| r.runs.len()).sum();
                let rects = if c.rects.len() > MAX_CUE_RECTS || bytes > MAX_IMAGE_CUE_BYTES {
                    &[]
                } else {
                    &c.rects[..]
                };
                self.u32(rects.len() as u32);
                for rect in rects {
                    self.u16(rect.x);
                    self.u16(rect.y);
                    self.u16(rect.width);
                    self.u16(rect.height);
                    self.u32(rect.runs.len() as u32);
                    self.0.extend_from_slice(&rect.runs);
                }
            }
            Message::MediaVideo(v) => {
                self.u8(kind::MEDIA_VIDEO);
                self.u32(v.session);
                self.u32(v.segment);
                self.video_format(&v.format);
                self.video_info(&v.info);
            }
            Message::SetMediaQuality { session, quality } => {
                self.u8(kind::SET_MEDIA_QUALITY);
                self.u32(*session);
                self.stream_quality(quality);
            }
            Message::MediaHealth(h) => {
                self.u8(kind::MEDIA_HEALTH);
                self.u32(h.session);
                self.u32(h.segment);
                self.i64(h.at.0);
                self.i64(h.interval_ns);
                for count in [
                    h.received,
                    h.fed,
                    h.decoded,
                    h.shown,
                    h.passed,
                    h.late,
                    h.late_out,
                    h.starved,
                    h.waiting_max,
                    h.ahead_max,
                ] {
                    self.u32(count);
                }
                self.i32(h.buffered_ms);
                self.f32(h.decode_ms_mean);
                self.f32(h.decode_ms_max);
                self.u64(h.bytes);
                self.f32(h.display_period_ms);
                self.u32(h.frames_missed);
                self.u8(h.thermal_status);
            }
            Message::Host { system } => {
                self.u8(kind::HOST);
                self.u8(system.code());
            }
        }
    }
    fn video_format(&mut self, v: &MediaVideoFormat) {
        self.u8(v.codec.code());
        self.u32(v.width);
        self.u32(v.height);
        self.u32(v.config.len() as u32);
        self.0.extend_from_slice(&v.config);
    }
    fn video_info(&mut self, i: &VideoInfo) {
        self.u32(i.frame_rate.0);
        self.u32(i.frame_rate.1);
        let c = &i.color;
        self.u8(c.primaries);
        self.u8(c.transfer);
        self.u8(c.matrix);
        self.bool(c.full_range);
        self.u8(c.bit_depth);
        self.bool(i.mastering.is_some());
        if let Some(m) = &i.mastering {
            m.primaries.iter().flatten().for_each(|v| self.u16(*v));
            self.u32(m.max_luminance);
            self.u32(m.min_luminance);
        }
        self.u16(i.max_cll);
        self.u16(i.max_fall);
        self.bool(i.hdr10plus);
        self.bool(i.transcoded);
        self.u8(i.rung.code());
        self.u32(i.kbps);
        self.u8(i.reason.code());
    }
    fn video_decoder(&mut self, d: &VideoDecoder) {
        self.u8(d.codec.code());
        self.bool(d.ten_bit);
        self.u32(d.max_width);
        self.u32(d.max_height);
        self.u64(d.max_pixel_rate);
        self.u32(d.max_kbps);
    }
    fn stream_quality(&mut self, q: &StreamQuality) {
        self.u8(q.resolution.code());
        self.u32(q.max_kbps);
    }
    fn media_track(&mut self, t: &MediaTrack) {
        self.u32(t.id);
        self.u8(t.kind.code());
        self.str(&t.codec);
        self.str(&t.language);
        self.str(&t.title);
        self.u8(t.channels);
        self.str(&t.layout);
        self.u16(t.flags);
    }
    fn track_choice(&mut self, c: &TrackChoice) {
        self.u32(c.audio);
        self.u32(c.subtitle);
        self.bool(c.forced_only);
        self.u8(c.mix.code());
    }
    fn track_key(&mut self, k: &TrackKey) {
        self.u32(k.id);
        self.str(&k.codec);
        self.str(&k.language);
        self.str(&k.title);
    }
    fn media_prefs(&mut self, p: &MediaPrefs) {
        let languages = &p.languages[..p.languages.len().min(MAX_LANGUAGES)];
        self.u32(languages.len() as u32);
        languages.iter().for_each(|l| self.str(l));
        self.u8(p.subtitles.code());
        self.bool(p.remembered.is_some());
        if let Some(m) = &p.remembered {
            self.track_key(&m.audio);
            self.track_key(&m.subtitle);
            self.bool(m.forced_only);
        }
        self.u8(p.mix.code());
        self.stream_quality(&p.quality);
    }
    fn media_frame(&mut self, h: MediaFrameHeader, data: &[u8]) {
        self.u8(kind::MEDIA_FRAME);
        self.u32(h.session);
        self.u32(h.segment);
        self.i64(h.pts_us);
        self.bool(h.keyframe);
        self.u32(h.offset);
        self.u32(h.total);
        self.u32(data.len() as u32);
        self.0.extend_from_slice(data);
    }
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, v: &str) {
        self.u32(v.len() as u32);
        self.0.extend_from_slice(v.as_bytes());
    }
    fn pose(&mut self, p: &Pose) {
        p.position
            .iter()
            .chain(&p.orientation)
            .for_each(|v| self.f32(*v));
    }
    fn velocity(&mut self, v: &Velocity) {
        v.linear.iter().chain(&v.angular).for_each(|x| self.f32(*x));
    }
    fn view(&mut self, v: &View) {
        self.pose(&v.pose);
        [v.fov.left, v.fov.right, v.fov.up, v.fov.down]
            .iter()
            .for_each(|x| self.f32(*x));
    }
    fn controller(&mut self, c: &ControllerState) {
        self.bool(c.active);
        self.pose(&c.grip);
        self.pose(&c.aim);
        self.velocity(&c.grip_velocity);
        self.u32(c.buttons);
        self.u32(c.touches);
        self.f32(c.trigger);
        self.f32(c.squeeze);
        self.f32(c.thumbstick[0]);
        self.f32(c.thumbstick[1]);
    }
    fn audio_format(&mut self, f: &AudioFormat) {
        self.u16(f.stream);
        self.u32(f.sample_rate);
        self.u8(f.channels);
    }
    fn audio(&mut self, header: &AudioHeader, samples: &[i16]) {
        self.u8(kind::AUDIO);
        self.audio_format(&header.format);
        self.u32(header.sequence);
        self.u64(header.first_frame);
        self.i64(header.present_at.0);
        self.u32(samples.len() as u32);
        self.0.reserve(samples.len() * 2);
        samples.iter().for_each(|s| self.i16(*s));
    }

    fn video(&mut self, header: &VideoHeader, data: &[u8]) {
        self.u8(kind::VIDEO_FRAME);
        self.u64(header.frame_index);
        self.i64(header.display_time_ns);
        self.bool(header.keyframe);
        header.views.iter().for_each(|v| self.view(v));
        self.u32(data.len() as u32);
        self.0.extend_from_slice(data);
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        if self.0.len() < n {
            return Err(DecodeError::Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    /// A field appended to its message after the message first shipped: a sender that predates
    /// it ends the payload before it.
    fn appended<T: Default>(
        &mut self,
        read: fn(&mut Self) -> Result<T, DecodeError>,
    ) -> Result<T, DecodeError> {
        if self.0.is_empty() {
            Ok(T::default())
        } else {
            read(self)
        }
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        Ok(self.take(N)?.try_into().expect("take returned N bytes"))
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }
    fn bool(&mut self) -> Result<bool, DecodeError> {
        Ok(self.u8()? != 0)
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn i64(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.array()?))
    }
    fn i32(&mut self) -> Result<i32, DecodeError> {
        Ok(i32::from_le_bytes(self.array()?))
    }
    fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    fn str(&mut self) -> Result<String, DecodeError> {
        let len = self.u32()? as usize;
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| DecodeError::InvalidString)
    }
    fn wifi_host(&mut self) -> Result<WifiHost, DecodeError> {
        let key = self.array()?;
        let name = self.str()?;
        let count = usize::from(self.u16()?);
        if count > MAX_WIFI_ADDRESSES {
            return Err(DecodeError::Malformed);
        }
        let addresses = (0..count).map(|_| self.str()).collect::<Result<_, _>>()?;
        Ok(WifiHost {
            key,
            name,
            addresses,
        })
    }
    fn library(&mut self) -> Result<Vec<LibraryApp>, DecodeError> {
        let count = usize::from(self.u16()?);
        if count > MAX_LIBRARY_APPS {
            return Err(DecodeError::Malformed);
        }
        let mut apps = Vec::with_capacity(count);
        for _ in 0..count {
            apps.push(LibraryApp {
                id: self.u32()?,
                name: self.str()?,
                running: self.bool()?,
                in_front: self.bool()?,
            });
        }
        Ok(apps)
    }
    fn media_listing(&mut self) -> Result<MediaListing, DecodeError> {
        let request = self.u32()?;
        let path = self.str()?;
        let title = self.str()?;
        let parent = self.str()?;
        let count = self.u32()? as usize;
        if count > MAX_MEDIA_ENTRIES {
            return Err(DecodeError::Malformed);
        }
        // Each entry takes at least 17 bytes, so a count the payload cannot hold reserves
        // nothing.
        let mut entries = Vec::with_capacity(count.min(self.0.len() / 17));
        for _ in 0..count {
            entries.push(MediaEntry {
                name: self.str()?,
                path: self.str()?,
                kind: MediaKind::from_code(self.u8()?),
                size: self.u64()?,
            });
        }
        Ok(MediaListing {
            request,
            path,
            title,
            parent,
            entries,
            note: self.str()?,
        })
    }
    fn media_started(&mut self) -> Result<MediaStarted, DecodeError> {
        let session = self.u32()?;
        let path = self.str()?;
        let title = self.str()?;
        let artist = self.str()?;
        let album = self.str()?;
        let duration_ms = self.u64()?;
        let video = if self.bool()? {
            Some(self.video_format()?)
        } else {
            None
        };
        Ok(MediaStarted {
            session,
            path,
            title,
            artist,
            album,
            duration_ms,
            video,
            track: self.u16()?,
            tracks: self.u16()?,
            video_info: self.appended(Reader::video_info)?,
        })
    }
    fn video_format(&mut self) -> Result<MediaVideoFormat, DecodeError> {
        let codec = VideoCodec::from_code(self.u8()?);
        let width = self.u32()?;
        let height = self.u32()?;
        let len = self.u32()? as usize;
        Ok(MediaVideoFormat {
            codec,
            width,
            height,
            config: self.take(len)?.to_vec(),
        })
    }
    fn video_info(&mut self) -> Result<VideoInfo, DecodeError> {
        let frame_rate = (self.u32()?, self.u32()?);
        let color = VideoColor {
            primaries: self.u8()?,
            transfer: self.u8()?,
            matrix: self.u8()?,
            full_range: self.bool()?,
            bit_depth: self.u8()?,
        };
        let mastering = if self.bool()? {
            let mut primaries = [[0u16; 2]; 4];
            for point in &mut primaries {
                *point = [self.u16()?, self.u16()?];
            }
            Some(Mastering {
                primaries,
                max_luminance: self.u32()?,
                min_luminance: self.u32()?,
            })
        } else {
            None
        };
        Ok(VideoInfo {
            frame_rate,
            color,
            mastering,
            max_cll: self.u16()?,
            max_fall: self.u16()?,
            hdr10plus: self.bool()?,
            transcoded: self.bool()?,
            rung: Resolution::from_code(self.u8()?),
            kbps: self.u32()?,
            reason: QualityReason::from_code(self.u8()?),
        })
    }
    fn video_decoders(&mut self) -> Result<Vec<VideoDecoder>, DecodeError> {
        let count = self.u32()? as usize;
        if count > MAX_VIDEO_DECODERS {
            return Err(DecodeError::Malformed);
        }
        (0..count)
            .map(|_| {
                Ok(VideoDecoder {
                    codec: VideoCodec::from_code(self.u8()?),
                    ten_bit: self.bool()?,
                    max_width: self.u32()?,
                    max_height: self.u32()?,
                    max_pixel_rate: self.u64()?,
                    max_kbps: self.u32()?,
                })
            })
            .collect()
    }
    fn stream_quality(&mut self) -> Result<StreamQuality, DecodeError> {
        Ok(StreamQuality {
            resolution: Resolution::from_code(self.u8()?),
            max_kbps: self.u32()?,
        })
    }
    fn media_track(&mut self) -> Result<MediaTrack, DecodeError> {
        Ok(MediaTrack {
            id: self.u32()?,
            kind: TrackKind::from_code(self.u8()?),
            codec: self.str()?,
            language: self.str()?,
            title: self.str()?,
            channels: self.u8()?,
            layout: self.str()?,
            flags: self.u16()?,
        })
    }
    fn track_choice(&mut self) -> Result<TrackChoice, DecodeError> {
        Ok(TrackChoice {
            audio: self.u32()?,
            subtitle: self.u32()?,
            forced_only: self.bool()?,
            mix: AudioMix::from_code(self.u8()?),
        })
    }
    fn media_tracks(&mut self) -> Result<MediaTracks, DecodeError> {
        let session = self.u32()?;
        let mut lists = [Vec::new(), Vec::new()];
        for list in &mut lists {
            let count = self.u32()? as usize;
            if count > MAX_MEDIA_TRACKS {
                return Err(DecodeError::Malformed);
            }
            *list = (0..count)
                .map(|_| self.media_track())
                .collect::<Result<_, _>>()?;
        }
        let [audio, subtitles] = lists;
        Ok(MediaTracks {
            session,
            audio,
            subtitles,
            chosen: self.track_choice()?,
            note: self.str()?,
        })
    }
    fn track_key(&mut self) -> Result<TrackKey, DecodeError> {
        Ok(TrackKey {
            id: self.u32()?,
            codec: self.str()?,
            language: self.str()?,
            title: self.str()?,
        })
    }
    fn media_prefs(&mut self) -> Result<MediaPrefs, DecodeError> {
        let count = self.u32()? as usize;
        if count > MAX_LANGUAGES {
            return Err(DecodeError::Malformed);
        }
        let languages = (0..count).map(|_| self.str()).collect::<Result<_, _>>()?;
        let subtitles = SubtitlePolicy::from_code(self.u8()?);
        let remembered = if self.bool()? {
            Some(TrackMemory {
                audio: self.track_key()?,
                subtitle: self.track_key()?,
                forced_only: self.bool()?,
            })
        } else {
            None
        };
        Ok(MediaPrefs {
            languages,
            subtitles,
            remembered,
            mix: AudioMix::from_code(self.u8()?),
            quality: self.stream_quality()?,
        })
    }
    fn media_image_cue(&mut self) -> Result<MediaImageCue, DecodeError> {
        let session = self.u32()?;
        let segment = self.u32()?;
        let start_us = self.i64()?;
        let end_us = self.i64()?;
        let canvas_width = self.u16()?;
        let canvas_height = self.u16()?;
        let colours = self.u32()? as usize;
        if colours > MAX_CUE_PALETTE {
            return Err(DecodeError::Malformed);
        }
        let palette = (0..colours)
            .map(|_| self.array::<4>())
            .collect::<Result<_, _>>()?;
        let count = self.u32()? as usize;
        if count > MAX_CUE_RECTS {
            return Err(DecodeError::Malformed);
        }
        let mut rects = Vec::with_capacity(count);
        let mut bytes = 0usize;
        for _ in 0..count {
            let (x, y, width, height) = (self.u16()?, self.u16()?, self.u16()?, self.u16()?);
            let len = self.u32()? as usize;
            bytes = bytes.saturating_add(len);
            if bytes > MAX_IMAGE_CUE_BYTES || !len.is_multiple_of(2) {
                return Err(DecodeError::Malformed);
            }
            rects.push(CueRect {
                x,
                y,
                width,
                height,
                runs: self.take(len)?.to_vec(),
            });
        }
        Ok(MediaImageCue {
            session,
            segment,
            start_us,
            end_us,
            canvas_width,
            canvas_height,
            palette,
            rects,
        })
    }
    fn media_health(&mut self) -> Result<MediaHealth, DecodeError> {
        Ok(MediaHealth {
            session: self.u32()?,
            segment: self.u32()?,
            at: ClientTime(self.i64()?),
            interval_ns: self.i64()?,
            received: self.u32()?,
            fed: self.u32()?,
            decoded: self.u32()?,
            shown: self.u32()?,
            passed: self.u32()?,
            late: self.u32()?,
            late_out: self.u32()?,
            starved: self.u32()?,
            waiting_max: self.u32()?,
            ahead_max: self.u32()?,
            buffered_ms: self.i32()?,
            decode_ms_mean: self.f32()?,
            decode_ms_max: self.f32()?,
            bytes: self.u64()?,
            display_period_ms: self.f32()?,
            frames_missed: self.u32()?,
            thermal_status: self.u8()?,
        })
    }
    fn f32s<const N: usize>(&mut self) -> Result<[f32; N], DecodeError> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Ok(out)
    }
    fn pose(&mut self) -> Result<Pose, DecodeError> {
        Ok(Pose {
            position: self.f32s()?,
            orientation: self.f32s()?,
        })
    }
    fn velocity(&mut self) -> Result<Velocity, DecodeError> {
        Ok(Velocity {
            linear: self.f32s()?,
            angular: self.f32s()?,
        })
    }
    fn view(&mut self) -> Result<View, DecodeError> {
        let pose = self.pose()?;
        let [left, right, up, down] = self.f32s()?;
        Ok(View {
            pose,
            fov: Fov {
                left,
                right,
                up,
                down,
            },
        })
    }
    fn controller(&mut self) -> Result<ControllerState, DecodeError> {
        Ok(ControllerState {
            active: self.bool()?,
            grip: self.pose()?,
            aim: self.pose()?,
            grip_velocity: self.velocity()?,
            buttons: self.u32()?,
            touches: self.u32()?,
            trigger: self.f32()?,
            squeeze: self.f32()?,
            thumbstick: self.f32s()?,
        })
    }
    fn client_stats(&mut self) -> Result<ClientStats, DecodeError> {
        Ok(ClientStats {
            at: ClientTime(self.i64()?),
            interval_ns: self.i64()?,
            frames_received: self.u32()?,
            frames_decoded: self.u32()?,
            frames_displayed: self.u32()?,
            frames_skipped: self.u32()?,
            frames_late: self.u32()?,
            decode_ms_mean: self.f32()?,
            decode_ms_max: self.f32()?,
            lateness_ms_mean: self.f32()?,
            lateness_ms_max: self.f32()?,
            decode_queue_max: self.u32()?,
            bytes_received: self.u64()?,
            render_frames: self.u32()?,
            display_period_ms: self.f32()?,
            frame_interval_ms_mean: self.f32()?,
            frame_interval_ms_max: self.f32()?,
            frames_missed: self.u32()?,
            audio_packets: self.u32()?,
            audio_late: self.u32()?,
            audio_lost: self.u32()?,
            audio_dropouts: self.u32()?,
            audio_underruns: self.u32()?,
            audio_buffered_ms: self.f32()?,
            battery_percent: self.u8()?,
            charging: self.u8()?,
            thermal_status: self.u8()?,
            route: self.u8()?,
        })
    }
    fn audio_format(&mut self) -> Result<AudioFormat, DecodeError> {
        Ok(AudioFormat {
            stream: self.u16()?,
            sample_rate: self.u32()?,
            channels: self.u8()?,
        })
    }
    /// The payload of an audio packet, after its kind.
    fn audio(&mut self) -> Result<AudioPacketRef<'a>, DecodeError> {
        let header = AudioHeader {
            format: self.audio_format()?,
            sequence: self.u32()?,
            first_frame: self.u64()?,
            present_at: ClientTime(self.i64()?),
        };
        let count = self.u32()? as usize;
        let channels = usize::from(header.format.channels);
        if !(1..=usize::from(MAX_AUDIO_CHANNELS)).contains(&channels)
            || !count.is_multiple_of(channels)
            || count / channels > MAX_AUDIO_FRAMES
        {
            return Err(DecodeError::Malformed);
        }
        Ok(AudioPacketRef {
            header,
            pcm: self.take(count * 2)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest_3() -> DeviceProfile {
        DeviceProfile {
            name: "Meta Quest 3".into(),
            eye_width: 1680,
            eye_height: 1760,
            refresh_rates: vec![72.0, 90.0, 120.0],
            refresh_rate: 90.0,
            interaction_profile: "/interaction_profiles/oculus/touch_controller".into(),
            supports_hevc: true,
            audio_sample_rate: 48_000,
            audio_channels: 2,
            video_decoders: vec![VideoDecoder {
                codec: VideoCodec::Hevc,
                ten_bit: true,
                max_width: 8192,
                max_height: 4320,
                max_pixel_rate: 1_000_000_000,
                max_kbps: 100_000,
            }],
            hdr: hdr::PQ | hdr::HLG,
        }
    }

    fn prefs() -> MediaPrefs {
        MediaPrefs {
            languages: vec!["eng".into(), "fre".into()],
            subtitles: SubtitlePolicy::ForcedOnly,
            remembered: Some(TrackMemory {
                audio: TrackKey {
                    id: 1,
                    codec: "truehd".into(),
                    language: "eng".into(),
                    title: "English TrueHD Atmos 7.1".into(),
                },
                subtitle: TrackKey {
                    id: NO_TRACK,
                    ..TrackKey::default()
                },
                forced_only: true,
            }),
            mix: AudioMix::Night,
            quality: StreamQuality {
                resolution: Resolution::P1080,
                max_kbps: 20_000,
            },
        }
    }

    fn video_info() -> VideoInfo {
        VideoInfo {
            frame_rate: (24_000, 1001),
            color: VideoColor {
                primaries: 9,
                transfer: 16,
                matrix: 9,
                full_range: false,
                bit_depth: 10,
            },
            mastering: Some(Mastering {
                primaries: [
                    [34_000, 16_000],
                    [13_250, 34_500],
                    [7500, 3000],
                    [15_635, 16_450],
                ],
                max_luminance: 40_000_000,
                min_luminance: 50,
            }),
            max_cll: 9877,
            max_fall: 934,
            hdr10plus: true,
            transcoded: false,
            rung: Resolution::Original,
            kbps: 24_000,
            reason: QualityReason::Chosen,
        }
    }

    fn track(id: u32, kind: TrackKind, codec: &str, flags: u16) -> MediaTrack {
        MediaTrack {
            id,
            kind,
            codec: codec.into(),
            language: "eng".into(),
            title: format!("Track {id}"),
            channels: if kind == TrackKind::Audio { 8 } else { 0 },
            layout: if kind == TrackKind::Audio {
                "7.1".into()
            } else {
                String::new()
            },
            flags,
        }
    }

    fn image_cue() -> MediaImageCue {
        MediaImageCue {
            session: 3,
            segment: 2,
            start_us: 62_000_000,
            end_us: i64::MAX,
            canvas_width: 1920,
            canvas_height: 1080,
            palette: vec![[0, 0, 0, 0], [255, 255, 255, 255]],
            rects: vec![CueRect {
                x: 700,
                y: 900,
                width: 4,
                height: 2,
                runs: vec![4, 1, 2, 0, 2, 1],
            }],
        }
    }

    const FORMAT: AudioFormat = AudioFormat {
        stream: 3,
        sample_rate: 48_000,
        channels: 2,
    };

    fn audio_packet() -> AudioPacket {
        AudioPacket {
            header: AudioHeader {
                format: FORMAT,
                sequence: 41,
                first_frame: 9_876_543_210,
                present_at: ClientTime(-123_456_789),
            },
            samples: (0..480).map(|i| (i * 131 - 30_000) as i16).collect(),
        }
    }

    /// Every kind of message, in kind order.
    fn samples() -> Vec<Message> {
        let view = View {
            pose: Pose {
                position: [0.03, 1.6, -0.1],
                orientation: [0.0, 0.1, 0.0, 0.995],
            },
            fov: Fov {
                left: -0.9,
                right: 0.8,
                up: 0.85,
                down: -0.95,
            },
        };
        let controller = ControllerState {
            active: true,
            grip: Pose {
                position: [0.2, 1.1, -0.3],
                orientation: [0.1, 0.2, 0.3, 0.9],
            },
            buttons: button::PRIMARY | button::TRIGGER,
            trigger: 0.75,
            thumbstick: [-0.5, 0.25],
            ..Default::default()
        };
        vec![
            Message::ClientHello(ClientHello {
                version: crate::PROTOCOL_VERSION,
                profile: quest_3(),
            }),
            Message::ServerHello(ServerHello {
                version: crate::PROTOCOL_VERSION,
                video_width: 3360,
                video_height: 1760,
            }),
            Message::Tracking(Box::new(Tracking {
                sample_time_ns: 123_456_789,
                head: view.pose,
                views: [view, view],
                controllers: [controller, ControllerState::default()],
                ..Default::default()
            })),
            Message::ClockPing { mac_ns: -5 },
            Message::ClockPong {
                mac_ns: 7,
                client_ns: 9,
            },
            Message::VideoFrame(VideoFrame {
                frame_index: 42,
                display_time_ns: 1_000,
                keyframe: true,
                views: [view, view],
                data: vec![0, 0, 0, 1, 0x40, 0x01],
            }),
            Message::Recenter,
            Message::Haptics(Haptics {
                hand: 1,
                amplitude: 0.5,
                duration_ns: 20_000_000,
                frequency: 0.0,
            }),
            Message::KeyframeRequest,
            Message::InputFocus { focused: false },
            Message::StreamEnded,
            Message::AudioStart(FORMAT),
            Message::Audio(audio_packet()),
            Message::AudioStop { stream: 3 },
            Message::Library(vec![
                LibraryApp {
                    id: 1,
                    name: "Kenbu".into(),
                    running: true,
                    in_front: true,
                },
                LibraryApp {
                    id: 2,
                    name: "hello_xr".into(),
                    running: false,
                    in_front: false,
                },
            ]),
            Message::AppIcon {
                id: 1,
                size: 2,
                rgba: (0..16).collect(),
            },
            Message::LaunchApp { id: 2 },
            Message::StopApp { id: 1 },
            Message::AppNotice {
                id: 2,
                text: "hello_xr could not start: no such file".into(),
            },
            Message::ClientStats(client_stats()),
            Message::BrowseMedia {
                request: 7,
                path: "/home/wearer/Pictures".into(),
            },
            Message::MediaListing(listing()),
            Message::FetchPicture {
                request: 8,
                path: "/home/wearer/Pictures/sea.jpg".into(),
                size: 256,
            },
            Message::MediaPicture(MediaPicture {
                request: 8,
                jpeg: vec![0xff, 0xd8, 0xff, 0xd9],
                note: String::new(),
            }),
            Message::PlayMedia {
                path: "/run/media/wearer/Drive/film.mkv".into(),
                start_ms: 90_000,
                prefs: prefs(),
            },
            Message::ControlMedia {
                session: 3,
                control: MediaControl::Seek {
                    position_ms: 61_500,
                },
            },
            Message::MediaStarted(MediaStarted {
                session: 3,
                path: "/run/media/wearer/Drive/film.mkv".into(),
                title: "Film".into(),
                artist: String::new(),
                album: String::new(),
                duration_ms: 5_400_000,
                video: Some(MediaVideoFormat {
                    codec: VideoCodec::Hevc,
                    width: 3840,
                    height: 2160,
                    config: vec![0, 0, 0, 1, 0x40, 0x01, 0x0c],
                }),
                track: 0,
                tracks: 0,
                video_info: video_info(),
            }),
            Message::MediaFrame(MediaFrame {
                session: 3,
                segment: 2,
                pts_us: -41_708,
                keyframe: true,
                offset: 4,
                total: 10,
                data: vec![1, 2, 3, 4, 5, 6],
            }),
            Message::MediaClock(MediaClock {
                session: 3,
                segment: 2,
                position_us: 61_500_000,
                at: ClientTime(123_456_789),
                paused: true,
            }),
            Message::MediaCue(MediaCue {
                session: 3,
                segment: 2,
                start_us: 62_000_000,
                end_us: 64_500_000,
                text: "Hello there".into(),
            }),
            Message::MediaEnded {
                session: 3,
                note: "the file could not be read".into(),
            },
            Message::PairWifi { key: [7; 32] },
            Message::WifiHost(WifiHost {
                key: [9; 32],
                name: "studio".into(),
                addresses: vec!["192.168.1.24:47801".into(), "[2001:db8::5]:47801".into()],
            }),
            Message::MediaTracks(MediaTracks {
                session: 3,
                audio: vec![
                    track(1, TrackKind::Audio, "truehd", track_flag::ORIGINAL),
                    track(2, TrackKind::from_code(9), "ac3", 0),
                ],
                subtitles: vec![track(
                    EXTERNAL_TRACK_BASE,
                    TrackKind::Subtitle,
                    "hdmv_pgs_subtitle",
                    track_flag::BITMAP | track_flag::EXTERNAL,
                )],
                chosen: TrackChoice {
                    audio: 1,
                    subtitle: EXTERNAL_TRACK_BASE,
                    forced_only: true,
                    mix: AudioMix::Dialogue,
                },
                note: "DVB subtitles cannot be shown yet".into(),
            }),
            Message::ChooseTracks {
                session: 3,
                choice: TrackChoice {
                    audio: 2,
                    subtitle: NO_TRACK,
                    forced_only: false,
                    mix: AudioMix::from_code(42),
                },
            },
            Message::MediaImageCue(image_cue()),
            Message::MediaVideo(MediaVideo {
                session: 3,
                segment: 4,
                format: MediaVideoFormat {
                    codec: VideoCodec::H264,
                    width: 1920,
                    height: 804,
                    config: vec![0, 0, 0, 1, 0x67],
                },
                info: VideoInfo {
                    mastering: None,
                    transcoded: true,
                    rung: Resolution::P1080,
                    reason: QualityReason::HeadsetBehind,
                    ..video_info()
                },
            }),
            Message::SetMediaQuality {
                session: 3,
                quality: StreamQuality {
                    resolution: Resolution::P720,
                    max_kbps: 0,
                },
            },
            Message::MediaHealth(MediaHealth {
                session: 3,
                segment: 4,
                at: ClientTime(-5),
                interval_ns: 1_000_000_000,
                received: 24,
                fed: 24,
                decoded: 23,
                shown: 22,
                passed: 1,
                late: 2,
                late_out: 3,
                starved: 4,
                waiting_max: 5,
                ahead_max: 13,
                buffered_ms: -40,
                decode_ms_mean: 9.5,
                decode_ms_max: 31.0,
                bytes: 3_000_000,
                display_period_ms: 11.111,
                frames_missed: 1,
                thermal_status: 2,
            }),
            Message::Host {
                system: HostSystem::Linux,
            },
        ]
    }

    fn listing() -> MediaListing {
        MediaListing {
            request: 7,
            path: "/home/wearer/Pictures".into(),
            title: "Pictures".into(),
            parent: "/home/wearer".into(),
            entries: vec![
                MediaEntry {
                    name: "walls".into(),
                    path: "/home/wearer/Pictures/walls".into(),
                    kind: MediaKind::Folder,
                    size: 0,
                },
                MediaEntry {
                    name: "sea.jpg".into(),
                    path: "/home/wearer/Pictures/sea.jpg".into(),
                    kind: MediaKind::Image,
                    size: 1_234_567,
                },
                MediaEntry {
                    name: "later".into(),
                    path: "/home/wearer/Pictures/later".into(),
                    kind: MediaKind::from_code(77),
                    size: 1,
                },
            ],
            note: String::new(),
        }
    }

    fn client_stats() -> ClientStats {
        ClientStats {
            at: ClientTime(-77),
            interval_ns: 1_000_000_000,
            frames_received: 90,
            frames_decoded: 89,
            frames_displayed: 88,
            frames_skipped: 1,
            frames_late: 2,
            decode_ms_mean: 4.5,
            decode_ms_max: 9.25,
            lateness_ms_mean: -3.0,
            lateness_ms_max: 11.0,
            decode_queue_max: 3,
            bytes_received: 0x0102_0304_0506,
            render_frames: 90,
            display_period_ms: 11.111,
            frame_interval_ms_mean: 11.2,
            frame_interval_ms_max: 22.4,
            frames_missed: 1,
            audio_packets: 200,
            audio_late: 4,
            audio_lost: 5,
            audio_dropouts: 6,
            audio_underruns: 7,
            audio_buffered_ms: 41.5,
            battery_percent: 87,
            charging: 1,
            thermal_status: ClientStats::UNKNOWN,
            route: 2,
        }
    }

    fn framed(messages: &[Message]) -> Vec<u8> {
        let mut stream = Vec::new();
        messages.iter().for_each(|m| encode_framed(m, &mut stream));
        stream
    }

    /// A frame of a kind no build knows, as a newer peer would send it.
    fn unknown(kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = ((payload.len() + 1) as u32).to_le_bytes().to_vec();
        frame.push(kind);
        frame.extend_from_slice(payload);
        frame
    }

    fn drain(decoder: &mut StreamDecoder) -> Vec<Message> {
        let mut out = Vec::new();
        while let Some(m) = decoder.next_message().unwrap() {
            out.push(m);
        }
        out
    }

    fn encoded(message: &Message) -> Vec<u8> {
        let mut bytes = Vec::new();
        encode(message, &mut bytes);
        bytes
    }

    #[test]
    fn every_message_round_trips() {
        for message in samples() {
            assert_eq!(decode(&encoded(&message)), Ok(Some(message)));
        }
    }

    /// Kinds are the wire contract with clients already installed on headsets: never renumber.
    #[test]
    fn every_kind_keeps_its_number() {
        let kinds: Vec<u8> = samples().iter().map(|m| encoded(m)[0]).collect();
        assert_eq!(kinds, (1..=40).collect::<Vec<u8>>());
    }

    #[test]
    fn a_host_says_its_system_in_one_byte_and_an_unknown_one_comes_through() {
        let systems = [
            (HostSystem::MacOs, 1),
            (HostSystem::Linux, 2),
            (HostSystem::Windows, 3),
            (HostSystem::from_code(9), 9),
        ];
        for (system, code) in systems {
            let message = Message::Host { system };
            assert_eq!(encoded(&message), [kind::HOST, code]);
            assert_eq!(decode(&[kind::HOST, code]), Ok(Some(message)));
        }
        assert!(matches!(
            decode(&[kind::HOST, 9]),
            Ok(Some(Message::Host {
                system: HostSystem::Other(_)
            }))
        ));
        assert_eq!(
            decode(&[kind::HOST, 2, 7, 7]),
            Ok(Some(Message::Host {
                system: HostSystem::Linux
            })),
            "fields a later computer appends are ignored"
        );
        assert_eq!(decode(&[kind::HOST]), Err(DecodeError::Truncated));
    }

    #[test]
    fn client_stats_keep_their_wire_layout() {
        let bytes = encoded(&Message::ClientStats(client_stats()));
        assert_eq!(bytes[0], kind::CLIENT_STATS);
        assert_eq!(
            bytes.len(),
            1 + 8 + 8 + 5 * 4 + 4 * 4 + 4 + 8 + 4 + 3 * 4 + 6 * 4 + 4 + 4
        );
        assert_eq!(bytes[1..9], (-77i64).to_le_bytes());
        assert_eq!(bytes[bytes.len() - 4..], [87, 1, 0xff, 2], "the bytes last");
        // Fields a later client appends are ignored.
        let mut longer = bytes.clone();
        longer.extend_from_slice(&[1, 2, 3, 4]);
        assert_eq!(
            decode(&longer),
            Ok(Some(Message::ClientStats(client_stats())))
        );
        assert_eq!(
            decode(&bytes[..bytes.len() - 1]),
            Err(DecodeError::Truncated)
        );
    }

    #[test]
    fn the_new_messages_keep_their_wire_layout() {
        let audio = Message::Audio(AudioPacket {
            header: AudioHeader {
                format: FORMAT,
                sequence: 41,
                first_frame: 0x0102_0304_0506_0708,
                present_at: ClientTime(-2),
            },
            samples: vec![1, -1],
        });
        #[rustfmt::skip]
        let expected: [&[u8]; 4] = [
            &[11],
            &[12, 3, 0, 0x80, 0xbb, 0, 0, 2],
            &[
                13, 3, 0, 0x80, 0xbb, 0, 0, 2,
                41, 0, 0, 0,
                8, 7, 6, 5, 4, 3, 2, 1,
                0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
                2, 0, 0, 0,
                1, 0, 0xff, 0xff,
            ],
            &[14, 3, 0],
        ];
        let messages = [
            Message::StreamEnded,
            Message::AudioStart(FORMAT),
            audio,
            Message::AudioStop { stream: 3 },
        ];
        for (message, bytes) in messages.iter().zip(expected) {
            assert_eq!(encoded(message), bytes, "{message:?}");
        }
        let hello = encoded(&Message::ClientHello(ClientHello {
            version: 2,
            profile: DeviceProfile {
                video_decoders: Vec::new(),
                hdr: 0,
                ..quest_3()
            },
        }));
        assert_eq!(
            hello[hello.len() - 10..],
            [0x80, 0xbb, 0, 0, 2, 0, 0, 0, 0, 0],
            "rate and channels, then no decoders and no HDR"
        );
    }

    #[test]
    fn media_kinds_keep_their_codes_and_unknown_ones_survive() {
        for (kind, code) in [
            (MediaKind::Folder, 1),
            (MediaKind::Drive, 2),
            (MediaKind::Video, 3),
            (MediaKind::Audio, 4),
            (MediaKind::Image, 5),
        ] {
            assert_eq!(kind.code(), code);
            assert_eq!(MediaKind::from_code(code), kind);
        }
        let MediaKind::Other(unknown) = MediaKind::from_code(77) else {
            panic!("77 is no kind this build knows");
        };
        assert_eq!((unknown.code(), MediaKind::Other(unknown).code()), (77, 77));
        assert!(MediaKind::Drive.is_folder() && !MediaKind::Other(unknown).is_folder());
        assert_eq!(VideoCodec::from_code(1), VideoCodec::H264);
        assert_eq!(VideoCodec::from_code(2), VideoCodec::Hevc);
        assert_eq!(VideoCodec::from_code(9).code(), 9);
        assert!(matches!(VideoCodec::from_code(9), VideoCodec::Other(_)));
    }

    #[test]
    fn a_listing_longer_than_the_limit_is_cut_when_sent_and_refused_when_read() {
        let entry = listing().entries[1].clone();
        let long = MediaListing {
            entries: vec![entry; MAX_MEDIA_ENTRIES + 5],
            ..listing()
        };
        let Ok(Some(Message::MediaListing(read))) = decode(&encoded(&Message::MediaListing(long)))
        else {
            panic!("a cut listing decodes");
        };
        assert_eq!(read.entries.len(), MAX_MEDIA_ENTRIES);
        let mut forged = encoded(&Message::MediaListing(MediaListing {
            entries: vec![],
            ..listing()
        }));
        let count_at = forged.len() - 4 - 4;
        forged[count_at..count_at + 4]
            .copy_from_slice(&(MAX_MEDIA_ENTRIES as u32 + 1).to_le_bytes());
        assert_eq!(decode(&forged), Err(DecodeError::Malformed));
    }

    #[test]
    fn a_listing_of_long_names_is_cut_to_the_byte_limit() {
        let name = "n".repeat(4096);
        let entry = MediaEntry {
            name: name.clone(),
            path: name,
            kind: MediaKind::Video,
            size: 1,
        };
        let long = MediaListing {
            entries: vec![entry; MAX_MEDIA_ENTRIES],
            ..listing()
        };
        let kept = long.sendable();
        assert!(kept < MAX_MEDIA_ENTRIES && kept > 0);
        let bytes = encoded(&Message::MediaListing(long));
        assert!(bytes.len() <= MAX_MESSAGE);
        let Ok(Some(Message::MediaListing(read))) = decode(&bytes) else {
            panic!("a cut listing decodes");
        };
        assert_eq!(read.entries.len(), kept);
    }

    #[test]
    fn a_media_frame_piece_must_fit_its_unit_and_the_chunk_limit() {
        let frame = |offset, total, len| {
            encoded(&Message::MediaFrame(MediaFrame {
                session: 1,
                segment: 1,
                pts_us: 0,
                keyframe: false,
                offset,
                total,
                data: vec![7; len],
            }))
        };
        assert!(matches!(decode(&frame(0, 10, 10)), Ok(Some(_))));
        assert_eq!(decode(&frame(4, 10, 7)), Err(DecodeError::Malformed));
        assert_eq!(decode(&frame(11, 10, 0)), Err(DecodeError::Malformed));
        assert_eq!(
            decode(&frame(u32::MAX, u32::MAX, 1)),
            Err(DecodeError::Malformed)
        );
        let big = MAX_MEDIA_CHUNK as u32 + 1;
        assert_eq!(
            decode(&frame(0, big, MAX_MEDIA_CHUNK + 1)),
            Err(DecodeError::Malformed)
        );
    }

    #[test]
    fn a_media_frame_framed_from_a_borrowed_buffer_is_the_message() {
        let Message::MediaFrame(frame) = samples().swap_remove(27) else {
            panic!("kind 28 is a media frame");
        };
        let header = MediaFrameHeader {
            session: frame.session,
            segment: frame.segment,
            pts_us: frame.pts_us,
            keyframe: frame.keyframe,
            offset: frame.offset,
            total: frame.total,
        };
        let mut borrowed = Vec::new();
        encode_media_frame_framed(header, &frame.data, &mut borrowed);
        assert_eq!(borrowed, framed(&[Message::MediaFrame(frame)]));
    }

    #[test]
    fn a_picture_past_the_limit_goes_as_none_and_a_forged_length_is_refused() {
        let huge = Message::MediaPicture(MediaPicture {
            request: 4,
            jpeg: vec![1; MAX_PICTURE_BYTES + 1],
            note: String::new(),
        });
        assert_eq!(
            decode(&encoded(&huge)),
            Ok(Some(Message::MediaPicture(MediaPicture {
                request: 4,
                jpeg: vec![],
                note: String::new(),
            })))
        );
        let mut forged = vec![kind::MEDIA_PICTURE, 4, 0, 0, 0];
        forged.extend_from_slice(&(MAX_PICTURE_BYTES as u32 + 1).to_le_bytes());
        assert_eq!(decode(&forged), Err(DecodeError::Malformed));
    }

    #[test]
    fn every_control_round_trips_and_an_unknown_one_is_malformed() {
        for control in [
            MediaControl::Pause,
            MediaControl::Resume,
            MediaControl::Seek { position_ms: 1 },
            MediaControl::Next,
            MediaControl::Previous,
            MediaControl::Stop,
        ] {
            let message = Message::ControlMedia {
                session: 9,
                control,
            };
            assert_eq!(decode(&encoded(&message)), Ok(Some(message)));
        }
        let mut bytes = encoded(&Message::ControlMedia {
            session: 9,
            control: MediaControl::Stop,
        });
        bytes[5] = 99;
        assert_eq!(decode(&bytes), Err(DecodeError::Malformed));
    }

    #[test]
    fn sound_alone_starts_without_a_video_format() {
        let song = Message::MediaStarted(MediaStarted {
            session: 4,
            path: "/home/wearer/Music/a.flac".into(),
            title: "A".into(),
            artist: "B".into(),
            album: "C".into(),
            duration_ms: 1,
            video: None,
            track: 2,
            tracks: 11,
            video_info: VideoInfo::default(),
        });
        assert_eq!(decode(&encoded(&song)), Ok(Some(song)));
    }

    /// Each message a field was appended to, as a peer from before it sends it: `cut` bytes
    /// shorter, read with the field's default.
    #[test]
    fn payloads_from_before_the_media_fields_decode_to_defaults() {
        let play = Message::PlayMedia {
            path: "/a.mkv".into(),
            start_ms: 5,
            prefs: prefs(),
        };
        let mut bytes = encoded(&play);
        let mut prefs_bytes = Vec::new();
        Writer(&mut prefs_bytes).media_prefs(&prefs());
        bytes.truncate(bytes.len() - prefs_bytes.len());
        assert_eq!(
            decode(&bytes),
            Ok(Some(Message::PlayMedia {
                path: "/a.mkv".into(),
                start_ms: 5,
                prefs: MediaPrefs::default(),
            }))
        );
        let Some(Message::MediaStarted(mut started)) = samples()
            .into_iter()
            .find(|m| matches!(m, Message::MediaStarted(_)))
        else {
            panic!("a MediaStarted sample");
        };
        let mut bytes = encoded(&Message::MediaStarted(started.clone()));
        let mut info = Vec::new();
        Writer(&mut info).video_info(&started.video_info);
        bytes.truncate(bytes.len() - info.len());
        started.video_info = VideoInfo::default();
        assert_eq!(decode(&bytes), Ok(Some(Message::MediaStarted(started))));
        let mut hello = encoded(&Message::ClientHello(ClientHello {
            version: 2,
            profile: quest_3(),
        }));
        hello.pop();
        let Ok(Some(Message::ClientHello(hello))) = decode(&hello) else {
            panic!("a hello without its HDR flags");
        };
        assert_eq!(
            (hello.profile.video_decoders.len(), hello.profile.hdr),
            (1, 0)
        );
        assert_eq!(TrackChoice::default().subtitle, NO_TRACK);
    }

    #[test]
    fn a_decoder_from_before_the_media_kinds_skips_them() {
        // A build that predates 34..=39 treats them as it treats any kind it does not know.
        for message in samples().iter().skip(33) {
            let mut bytes = encoded(message);
            bytes[0] = 99;
            assert_eq!(decode(&bytes), Ok(None), "{message:?}");
        }
    }

    #[test]
    fn media_lists_past_their_limits_are_malformed() {
        let many = |n: usize| MediaTracks {
            audio: (0..n as u32)
                .map(|i| track(i, TrackKind::Audio, "ac3", 0))
                .collect(),
            ..MediaTracks::default()
        };
        let mut bytes = encoded(&Message::MediaTracks(many(MAX_MEDIA_TRACKS + 3)));
        let Ok(Some(Message::MediaTracks(cut))) = decode(&bytes) else {
            panic!("cut to the limit when sent");
        };
        assert_eq!(cut.audio.len(), MAX_MEDIA_TRACKS);
        bytes[5..9].copy_from_slice(&(MAX_MEDIA_TRACKS as u32 + 1).to_le_bytes());
        assert_eq!(decode(&bytes), Err(DecodeError::Malformed));

        let mut cue = image_cue();
        cue.palette = vec![[1, 2, 3, 4]; 300];
        let Ok(Some(Message::MediaImageCue(sent))) = decode(&encoded(&Message::MediaImageCue(cue)))
        else {
            panic!("a palette cut to the limit");
        };
        assert_eq!(sent.palette.len(), 256);
        let mut bytes = encoded(&Message::MediaImageCue(image_cue()));
        // The palette's count follows 4 + 4 + 8 + 8 + 2 + 2 bytes after the kind.
        bytes[29..33].copy_from_slice(&257u32.to_le_bytes());
        assert_eq!(decode(&bytes), Err(DecodeError::Malformed));

        let mut big = image_cue();
        big.rects[0].runs = vec![1; MAX_IMAGE_CUE_BYTES + 2];
        let Ok(Some(Message::MediaImageCue(cleared))) =
            decode(&encoded(&Message::MediaImageCue(big.clone())))
        else {
            panic!("an oversized cue goes as a clear one");
        };
        assert!(cleared.rects.is_empty());
        let mut forged = encoded(&Message::MediaImageCue(image_cue()));
        let at = forged.len() - 6 - 4;
        forged[at..at + 4].copy_from_slice(&((MAX_IMAGE_CUE_BYTES + 2) as u32).to_le_bytes());
        assert_eq!(decode(&forged), Err(DecodeError::Malformed));
    }

    #[test]
    fn an_icon_always_carries_the_pixels_its_size_promises() {
        let short = Message::AppIcon {
            id: 3,
            size: 2,
            rgba: vec![255; 4],
        };
        let padded: Vec<u8> = [255; 4].into_iter().chain([0; 12]).collect();
        assert_eq!(
            decode(&encoded(&short)),
            Ok(Some(Message::AppIcon {
                id: 3,
                size: 2,
                rgba: padded
            }))
        );
        let mut huge = encoded(&Message::LaunchApp { id: 0 });
        huge[0] = kind::APP_ICON;
        huge.extend_from_slice(&(MAX_ICON_SIZE + 1).to_le_bytes());
        assert_eq!(decode(&huge), Err(DecodeError::Malformed));
    }

    #[test]
    fn a_library_longer_than_the_limit_is_malformed() {
        let mut bytes = vec![kind::LIBRARY];
        bytes.extend_from_slice(&((MAX_LIBRARY_APPS + 1) as u16).to_le_bytes());
        assert_eq!(decode(&bytes), Err(DecodeError::Malformed));
    }

    #[test]
    fn stream_decoder_reassembles_byte_by_byte() {
        let messages = samples();
        let mut decoder = StreamDecoder::default();
        let mut out = Vec::new();
        for byte in framed(&messages) {
            decoder.push(&[byte]);
            out.extend(drain(&mut decoder));
        }
        assert_eq!(out, messages);
    }

    #[test]
    fn unknown_kinds_are_skipped_and_the_stream_stays_in_sync() {
        let known = samples();
        let mut stream = Vec::new();
        for (i, message) in known.iter().enumerate() {
            // Payloads that look like length prefixes and kinds, to catch a decoder that reads
            // into a skipped frame.
            stream.extend(unknown(200 + i as u8, &[4, 0, 0, 0, 7, 0xff][..i % 7]));
            encode_framed(message, &mut stream);
        }
        stream.extend(unknown(255, &vec![0xab; 70_000]));
        stream.extend(unknown(0, &[]));

        let mut whole = StreamDecoder::default();
        whole.push(&stream);
        assert_eq!(drain(&mut whole), known);
        assert_eq!(whole.skipped(), known.len() as u64 + 2);

        for chunk in [1, 3, 4096] {
            let mut pieces = StreamDecoder::default();
            let mut out = Vec::new();
            for piece in stream.chunks(chunk) {
                pieces.push(piece);
                out.extend(drain(&mut pieces));
            }
            assert_eq!(out, known, "pushed {chunk} bytes at a time");
            assert_eq!(pieces.skipped(), known.len() as u64 + 2);
        }
    }

    #[test]
    fn a_datagram_of_an_unknown_kind_decodes_to_nothing() {
        assert_eq!(decode(&[200, 1, 2, 3]), Ok(None));
        assert_eq!(decode(&[0]), Ok(None));
    }

    #[test]
    fn bytes_after_the_known_fields_are_ignored() {
        for message in samples() {
            let mut bytes = encoded(&message);
            bytes.extend_from_slice(&[0xab; 9]);
            assert_eq!(decode(&bytes), Ok(Some(message)));
        }
    }

    #[test]
    fn a_hello_from_before_the_audio_fields_still_shows_its_version() {
        let mut bytes = encoded(&Message::ClientHello(ClientHello {
            version: 1,
            profile: quest_3(),
        }));
        let decoders = 4 + quest_3().video_decoders.len() * (1 + 1 + 4 + 4 + 8 + 4);
        bytes.truncate(bytes.len() - 5 - decoders - 1);
        let Ok(Some(Message::ClientHello(hello))) = decode(&bytes) else {
            panic!("an older hello must decode");
        };
        assert_eq!(hello.version, 1);
        assert_eq!(hello.profile.name, "Meta Quest 3");
        assert_eq!(
            (
                hello.profile.audio_sample_rate,
                hello.profile.audio_channels
            ),
            (0, 0),
            "no audio output"
        );
    }

    #[test]
    fn the_new_media_codes_keep_their_numbers() {
        assert_eq!(
            [
                TrackKind::Audio.code(),
                TrackKind::Subtitle.code(),
                AudioMix::Standard.code(),
                AudioMix::Night.code(),
                AudioMix::Dialogue.code(),
                SubtitlePolicy::Foreign.code(),
                SubtitlePolicy::Off.code(),
                Resolution::Auto.code(),
                Resolution::Original.code(),
                Resolution::P2160.code(),
                Resolution::P720.code(),
                QualityReason::Chosen.code(),
                QualityReason::Recovered.code(),
            ],
            [1, 2, 0, 1, 2, 0, 3, 0, 1, 2, 5, 1, 6]
        );
        assert_eq!(Resolution::from_code(42).code(), 42);
    }

    #[test]
    fn audio_reads_in_place_as_it_decodes() {
        let packet = audio_packet();
        let bytes = encoded(&Message::Audio(packet.clone()));
        let view = AudioPacketRef::decode(&bytes).unwrap().unwrap();
        assert_eq!(view.header, packet.header);
        assert_eq!(view.frames(), 240);
        assert_eq!(view.samples().len(), 480);
        assert!(view.samples().eq(packet.samples.iter().copied()));
        assert_eq!(view.to_packet(), packet);
        for other in samples().iter().filter(|m| !matches!(m, Message::Audio(_))) {
            assert_eq!(
                AudioPacketRef::decode(&encoded(other)),
                Ok(None),
                "{other:?}"
            );
        }
    }

    #[test]
    fn audio_framed_from_a_borrowed_buffer_is_the_message() {
        let packet = audio_packet();
        let mut borrowed = Vec::new();
        encode_audio_framed(&packet.header, &packet.samples, &mut borrowed);
        assert_eq!(borrowed, framed(&[Message::Audio(packet)]));
    }

    #[test]
    fn video_framed_from_a_borrowed_buffer_is_the_message() {
        let header = VideoHeader {
            frame_index: 7,
            display_time_ns: -3,
            keyframe: true,
            views: [View::default(); 2],
        };
        let data = [0, 0, 0, 1, 0x40, 0x01, 9];
        let mut borrowed = Vec::new();
        encode_video_framed(&header, &data, &mut borrowed);
        let frame = VideoFrame {
            frame_index: header.frame_index,
            display_time_ns: header.display_time_ns,
            keyframe: header.keyframe,
            views: header.views,
            data: data.to_vec(),
        };
        assert_eq!(borrowed, framed(&[Message::VideoFrame(frame)]));
    }

    #[test]
    fn units_come_out_whole_and_undecoded() {
        let mut stream = framed(&[Message::Recenter]);
        stream.extend(unknown(250, &[1, 2]));
        stream.extend(framed(&[Message::Audio(audio_packet())]));
        let mut decoder = StreamDecoder::default();
        decoder.push(&stream[..stream.len() - 1]);
        assert_eq!(decoder.next_unit(), Ok(Some(&[kind::RECENTER][..])));
        assert_eq!(decoder.next_unit(), Ok(Some(&[250, 1, 2][..])));
        assert_eq!(decoder.next_unit(), Ok(None), "the audio is one byte short");
        decoder.push(&stream[stream.len() - 1..]);
        let unit = decoder.next_unit().unwrap().unwrap();
        let view = AudioPacketRef::decode(unit).unwrap().unwrap();
        assert_eq!(view.header, audio_packet().header);
        assert_eq!(decoder.next_unit(), Ok(None));
        assert_eq!(decoder.skipped(), 0, "only next_message skips");
    }

    #[test]
    fn audio_outside_the_limits_is_malformed_and_skipped() {
        let packet = |channels: u8, count: usize| {
            Message::Audio(AudioPacket {
                header: AudioHeader {
                    format: AudioFormat { channels, ..FORMAT },
                    ..AudioHeader::default()
                },
                samples: vec![1; count],
            })
        };
        let largest = 2 * MAX_AUDIO_FRAMES;
        let bad = [
            packet(0, 0),
            packet(2, 3),
            packet(MAX_AUDIO_CHANNELS + 1, 3 * 10),
            packet(2, largest + 2),
        ];
        for message in &bad {
            let bytes = encoded(message);
            assert_eq!(decode(&bytes), Err(DecodeError::Malformed), "{message:?}");
            assert_eq!(AudioPacketRef::decode(&bytes), Err(DecodeError::Malformed));
        }
        let mut stream = framed(&bad);
        stream.extend(framed(&[packet(2, largest), Message::StreamEnded]));

        let mut decoder = StreamDecoder::default();
        decoder.push(&stream);
        for _ in &bad {
            assert_eq!(decoder.next_message(), Err(DecodeError::Malformed));
        }
        assert!(matches!(
            decoder.next_message(),
            Ok(Some(Message::Audio(p))) if p.frames() == MAX_AUDIO_FRAMES
        ));
        assert_eq!(decoder.next_message(), Ok(Some(Message::StreamEnded)));
        assert_eq!(decoder.next_message(), Ok(None));
    }

    #[test]
    fn audio_frames_count_every_channel_once() {
        assert_eq!(audio_packet().frames(), 240);
    }

    #[test]
    fn rejects_truncated_messages_and_impossible_lengths() {
        assert_eq!(decode(&[kind::TRACKING, 1, 2]), Err(DecodeError::Truncated));
        assert_eq!(decode(&[]), Err(DecodeError::Truncated));
        let audio = encoded(&Message::Audio(audio_packet()));
        assert_eq!(
            AudioPacketRef::decode(&audio[..audio.len() - 1]),
            Err(DecodeError::Truncated)
        );

        let mut decoder = StreamDecoder::default();
        decoder.push(&((MAX_MESSAGE + 1) as u32).to_le_bytes());
        assert_eq!(
            decoder.next_message(),
            Err(DecodeError::TooLarge(MAX_MESSAGE + 1))
        );
        assert_eq!(
            decoder.next_unit(),
            Err(DecodeError::TooLarge(MAX_MESSAGE + 1))
        );
    }
}
