/// Position in metres, orientation as a unit quaternion `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub position: [f32; 3],
    pub orientation: [f32; 4],
}

impl Pose {
    pub const IDENTITY: Pose = Pose {
        position: [0.0; 3],
        orientation: [0.0, 0.0, 0.0, 1.0],
    };
}

/// Half-angles in radians, OpenXR convention (left and down negative).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fov {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity {
    pub linear: [f32; 3],
    pub angular: [f32; 3],
}

/// One eye: pose and field of view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub pose: Pose,
    pub fov: Fov,
}

/// Bitflags for [`ControllerState::buttons`] and [`ControllerState::touches`].
pub mod button {
    pub const PRIMARY: u32 = 1 << 0; // A / X
    pub const SECONDARY: u32 = 1 << 1; // B / Y
    pub const THUMBSTICK: u32 = 1 << 2;
    pub const MENU: u32 = 1 << 3;
    pub const TRIGGER: u32 = 1 << 4;
    pub const SQUEEZE: u32 = 1 << 5;
    pub const THUMBREST: u32 = 1 << 6;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerState {
    pub active: bool,
    /// Poses in the client's tracking space.
    pub grip: Pose,
    pub aim: Pose,
    pub grip_velocity: Velocity,
    pub buttons: u32,
    pub touches: u32,
    pub trigger: f32,
    pub squeeze: f32,
    pub thumbstick: [f32; 2],
}

/// Nanoseconds on the headset client's clock (CLOCK_MONOTONIC on Android). The Mac converts
/// into it with its clock mapping; the client compares it with its own clock directly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientTime(pub i64);

/// Everything the Mac needs to configure itself for a headset; the Mac assumes nothing else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceProfile {
    pub name: String,
    /// Recommended per-eye render size.
    pub eye_width: u32,
    pub eye_height: u32,
    pub refresh_rates: Vec<f32>,
    pub refresh_rate: f32,
    pub interaction_profile: String,
    pub supports_hevc: bool,
    /// The rate the client's audio output runs at; the Mac sends audio at this rate and no
    /// other. 0: the client plays no audio, so the Mac sends none.
    pub audio_sample_rate: u32,
    /// At most [`MAX_AUDIO_CHANNELS`].
    pub audio_channels: u8,
}

/// The client's first message on every link. `version` leads the payload in every protocol
/// version, so the Mac can always read it and refuse a client it cannot serve.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientHello {
    pub version: u16,
    pub profile: DeviceProfile,
}

/// Starts a video stream: frames of this size follow, the first a keyframe.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerHello {
    pub version: u16,
    /// Encoded video size, both eyes side by side.
    pub video_width: u32,
    pub video_height: u32,
}

/// A tracking sample. Times are the client's clock, nanoseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracking {
    pub sample_time_ns: i64,
    /// Head pose in the client's tracking space (STAGE, floor at y = 0).
    pub head: Pose,
    pub head_velocity: Velocity,
    /// Eyes relative to the head.
    pub views: [View; 2],
    pub controllers: [ControllerState; 2],
}

/// An encoded video frame and the views it was rendered for, in the client's tracking space.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoFrame {
    pub frame_index: u64,
    /// When the frame was predicted to be displayed, client clock.
    pub display_time_ns: i64,
    pub keyframe: bool,
    pub views: [View; 2],
    /// Annex-B HEVC access unit.
    pub data: Vec<u8>,
}

/// Everything in a [`VideoFrame`] but its data.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoHeader {
    pub frame_index: u64,
    /// When the frame was predicted to be displayed, client clock.
    pub display_time_ns: i64,
    pub keyframe: bool,
    pub views: [View; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haptics {
    pub hand: u8,
    pub amplitude: f32,
    /// 0 stops any running vibration.
    pub duration_ns: i64,
    pub frequency: f32,
}

/// One app the Mac can start for the headset (docs/ARCHITECTURE.md § App library).
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryApp {
    /// The Mac's number for the app on this link; [`Message::AppIcon`], [`Message::LaunchApp`]
    /// and [`Message::StopApp`] name it by this.
    pub id: u32,
    pub name: String,
    /// It runs on the Mac.
    pub running: bool,
    /// Its video is what the headset shows.
    pub in_front: bool,
}

/// The most apps one [`Message::Library`] lists.
pub const MAX_LIBRARY_APPS: usize = 256;
/// An app's icon is at most this many pixels on a side.
pub const MAX_ICON_SIZE: u16 = 256;

/// The most frames one [`AudioPacket`] carries (10 ms at 48 kHz), so a receiver can hold any
/// packet in storage sized once.
pub const MAX_AUDIO_FRAMES: usize = 480;
pub const MAX_AUDIO_CHANNELS: u8 = 2;

/// What an audio stream carries. Every packet repeats it, so a receiver that missed
/// [`Message::AudioStart`] still knows what it is playing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AudioFormat {
    /// One continuous capture. A new value restarts playout.
    pub stream: u16,
    /// The client's [`DeviceProfile::audio_sample_rate`].
    pub sample_rate: u32,
    pub channels: u8,
}

/// Everything in an [`AudioPacket`] but its samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioHeader {
    pub format: AudioFormat,
    /// +1 per packet within a stream; a gap is a lost packet.
    pub sequence: u32,
    /// Index of the packet's first frame, counted from the start of the stream on the Mac's
    /// audio clock.
    pub first_frame: u64,
    /// When that frame is to be heard.
    pub present_at: ClientTime,
}

/// One period of the app's audio, scheduled on the client's clock.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPacket {
    pub header: AudioHeader,
    /// Signed 16-bit PCM, interleaved, `header.format.channels` samples per frame. A decoded
    /// packet holds 1 to [`MAX_AUDIO_CHANNELS`] channels and at most [`MAX_AUDIO_FRAMES`] whole
    /// frames.
    pub samples: Vec<i16>,
}

impl AudioPacket {
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.header.format.channels.max(1))
    }
}

/// What only the headset can count, for the Mac's telemetry (docs/ARCHITECTURE.md § Telemetry).
/// Counts and means cover the `interval_ns` that ends at `at`. A `u8` field the client cannot
/// read is [`ClientStats::UNKNOWN`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClientStats {
    pub at: ClientTime,
    pub interval_ns: i64,
    /// Video frames that arrived from the Mac.
    pub frames_received: u32,
    /// Pictures the decoder produced.
    pub frames_decoded: u32,
    /// Pictures a display frame showed for the first time.
    pub frames_displayed: u32,
    /// Frames dropped before decoding: a backlog cut, or frames ahead of the keyframe the
    /// decoder waits for.
    pub frames_skipped: u32,
    /// Pictures first shown more than half a display period after the display time they were
    /// rendered for.
    pub frames_late: u32,
    /// From queueing an access unit to its decoded picture.
    pub decode_ms_mean: f32,
    pub decode_ms_max: f32,
    /// Display time of the frame that first showed each picture minus the display time it was
    /// rendered for; negative is early.
    pub lateness_ms_mean: f32,
    pub lateness_ms_max: f32,
    /// Most frames waiting for the decoder at once.
    pub decode_queue_max: u32,
    /// Bytes read from the link.
    pub bytes_received: u64,
    /// Display frames the client's OpenXR loop ran.
    pub render_frames: u32,
    /// `XrFrameState::predictedDisplayPeriod`.
    pub display_period_ms: f32,
    /// Between successive predicted display times.
    pub frame_interval_ms_mean: f32,
    pub frame_interval_ms_max: f32,
    /// Display frames more than 1.5 periods after the one before: frames the loop missed.
    pub frames_missed: u32,
    /// Audio packets the player took from its ring.
    pub audio_packets: u32,
    /// Audio packets that arrived after all their frames were due.
    pub audio_late: u32,
    pub audio_lost: u32,
    /// Fades for audio that was missing when it was due.
    pub audio_dropouts: u32,
    /// The audio output's own underruns.
    pub audio_underruns: u32,
    /// How far the newest received audio is ahead of what plays.
    pub audio_buffered_ms: f32,
    /// 0 to 100.
    pub battery_percent: u8,
    /// 1 while charging, 0 while not.
    pub charging: u8,
    /// Android's `PowerManager.THERMAL_STATUS_*`: 0 none, 1 light ... 6 shutdown.
    pub thermal_status: u8,
    /// How the link runs: 0 none, 1 adb, 2 USB networking.
    pub route: u8,
}

impl ClientStats {
    pub const UNKNOWN: u8 = u8::MAX;
}

/// A wire code this build does not know. Only decoding makes one, so a known code always
/// arrives as its own variant and every value survives a round trip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Unknown(u8);

impl Unknown {
    pub fn code(self) -> u8 {
        self.0
    }
}

impl std::fmt::Display for Unknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// What a [`MediaEntry`] is. A kind this build does not know arrives as `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Folder,
    /// A removable drive's top folder.
    Drive,
    Video,
    Audio,
    Image,
    Other(Unknown),
}

impl MediaKind {
    pub fn code(self) -> u8 {
        match self {
            MediaKind::Folder => 1,
            MediaKind::Drive => 2,
            MediaKind::Video => 3,
            MediaKind::Audio => 4,
            MediaKind::Image => 5,
            MediaKind::Other(unknown) => unknown.code(),
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => MediaKind::Folder,
            2 => MediaKind::Drive,
            3 => MediaKind::Video,
            4 => MediaKind::Audio,
            5 => MediaKind::Image,
            code => MediaKind::Other(Unknown(code)),
        }
    }

    /// Opening it lists what it holds.
    pub fn is_folder(self) -> bool {
        matches!(self, MediaKind::Folder | MediaKind::Drive)
    }
}

/// One thing in a folder of the Mac's (docs/ARCHITECTURE.md § Media).
#[derive(Clone, Debug, PartialEq)]
pub struct MediaEntry {
    pub name: String,
    /// The Mac's own name for it, which the client sends back as is to open it.
    pub path: String,
    pub kind: MediaKind,
    /// Bytes; 0 for folders.
    pub size: u64,
}

/// The answer to [`Message::BrowseMedia`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaListing {
    pub request: u32,
    /// The folder listed, as the Mac names it; empty for the places (home, drives).
    pub path: String,
    /// What to call it.
    pub title: String,
    /// The folder above it, or empty for the places.
    pub parent: String,
    /// Folders first, then by name.
    pub entries: Vec<MediaEntry>,
    /// For the wearer: why the folder could not be listed or was cut short; empty when it was
    /// listed whole.
    pub note: String,
}

/// The answer to [`Message::FetchPicture`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaPicture {
    pub request: u32,
    /// A baseline JPEG, upright, at most the size asked for on its longer side; empty when the
    /// entry has no picture.
    pub jpeg: Vec<u8>,
    /// Why there is none; empty when there is one.
    pub note: String,
}

/// A coding format a [`MediaVideoFormat`] carries. The Mac converts anything else to one of
/// these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Other(Unknown),
}

impl VideoCodec {
    pub fn code(self) -> u8 {
        match self {
            VideoCodec::H264 => 1,
            VideoCodec::Hevc => 2,
            VideoCodec::Other(unknown) => unknown.code(),
        }
    }

    pub fn from_code(code: u8) -> Self {
        match code {
            1 => VideoCodec::H264,
            2 => VideoCodec::Hevc,
            code => VideoCodec::Other(Unknown(code)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaVideoFormat {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    /// The parameter sets the decoder is configured with, Annex-B.
    pub config: Vec<u8>,
}

/// A movie or a song started playing (docs/ARCHITECTURE.md § Media). Its sound comes as an
/// ordinary audio stream; its pictures as [`Message::MediaFrame`]s.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaStarted {
    /// Names this playback in every message about it; it counts up across links.
    pub session: u32,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when unknown.
    pub duration_ms: u64,
    /// `None` for sound alone.
    pub video: Option<MediaVideoFormat>,
    /// Which of the folder's tracks this is, from 1, and how many there are; 0 for a movie.
    pub track: u16,
    pub tracks: u16,
}

/// One access unit of a playing movie, Annex-B, or a piece of one: a unit larger than
/// [`MAX_MEDIA_CHUNK`] is cut into pieces so sound and clock pings are not held up behind it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaFrame {
    pub session: u32,
    /// Counts the times the Mac restarted the stream, at a seek; a segment's first unit is a
    /// keyframe, and units of an older segment are stale.
    pub segment: u32,
    /// Media time, microseconds.
    pub pts_us: i64,
    pub keyframe: bool,
    /// Where `data` starts in the unit, and the unit's whole length.
    pub offset: u32,
    pub total: u32,
    pub data: Vec<u8>,
}

/// Where a playback is: media time `position_us` is shown and heard at client time `at`, and
/// from there runs at rate 1 unless `paused`. Sent at every start, seek, pause and resume, and
/// about once a second between.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaClock {
    pub session: u32,
    pub segment: u32,
    pub position_us: i64,
    pub at: ClientTime,
    pub paused: bool,
}

/// A subtitle: `text` is shown from media time `start_us` until `end_us`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaCue {
    pub session: u32,
    pub segment: u32,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

/// What the wearer asks of the playing media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControl {
    Pause,
    Resume,
    Seek {
        position_ms: u64,
    },
    /// The folder's next or previous track.
    Next,
    Previous,
    Stop,
}

/// A Mac the headset can reach over Wi-Fi.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiHost {
    /// The key its Wi-Fi node is known by.
    pub key: [u8; 32],
    /// What the wearer knows it by: its host name.
    pub name: String,
    /// Where it listens on the local network, as `ip:port`; mDNS finds it again once these
    /// change.
    pub addresses: Vec<String>,
}

/// The most addresses one [`WifiHost`] carries.
pub const MAX_WIFI_ADDRESSES: usize = 32;
/// The most entries one [`MediaListing`] carries.
pub const MAX_MEDIA_ENTRIES: usize = 20_000;
/// The most bytes the entries of one [`MediaListing`] take on the wire: room to spare inside a
/// framed message, however long their names.
pub const MAX_MEDIA_LISTING_BYTES: usize = 16 << 20;
/// The largest piece of an access unit one [`Message::MediaFrame`] carries.
pub const MAX_MEDIA_CHUNK: usize = 256 << 10;
/// The largest JPEG one [`MediaPicture`] carries.
pub const MAX_PICTURE_BYTES: usize = 16 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    ClientHello(ClientHello),
    ServerHello(ServerHello),
    Tracking(Box<Tracking>),
    /// Mac → client; the client answers immediately with a pong echoing `mac_ns`.
    ClockPing {
        mac_ns: i64,
    },
    ClockPong {
        mac_ns: i64,
        client_ns: i64,
    },
    VideoFrame(VideoFrame),
    /// The headset's system recenter fired.
    Recenter,
    Haptics(Haptics),
    /// The client lost decoder state and needs a keyframe to recover.
    KeyframeRequest,
    /// Client → Mac: whether the app has input focus. OpenLoop's menu takes it while open; the
    /// runtime then moves the app's session to VISIBLE, which apps answer by pausing.
    InputFocus {
        focused: bool,
    },
    /// Mac → client: the app's video stream is over. The client drops what it holds of it and
    /// shows its idle state until the next [`ServerHello`].
    StreamEnded,
    /// Mac → client: an audio stream starts and its packets follow, so the client can open its
    /// output ahead of them. One stream plays at a time; this one replaces any other.
    AudioStart(AudioFormat),
    /// Mac → client.
    Audio(AudioPacket),
    /// Mac → client: no more packets of `stream` will come.
    AudioStop {
        stream: u16,
    },
    /// Mac → client: the apps the Mac can start, sent once the client is greeted and again on any
    /// change; it replaces the list before it.
    Library(Vec<LibraryApp>),
    /// Mac → client: the icon of library app `id`, `size` × `size` pixels of straight-alpha RGBA8,
    /// rows top first; sent once per app per link, after a [`Message::Library`] lists it.
    AppIcon {
        id: u32,
        size: u16,
        rgba: Vec<u8>,
    },
    /// Client → Mac: start library app `id` on the Mac.
    LaunchApp {
        id: u32,
    },
    /// Client → Mac: stop library app `id`.
    StopApp {
        id: u32,
    },
    /// Mac → client: what became of a launch or stop of `id` that did not go as asked, for the
    /// wearer to read.
    AppNotice {
        id: u32,
        text: String,
    },
    /// Client → Mac, about once a second.
    ClientStats(ClientStats),
    /// Client → Mac: list folder `path`, or the places (home, drives) for an empty one. Only
    /// folders and media are listed, and only under the places (docs/ARCHITECTURE.md § Media).
    BrowseMedia {
        request: u32,
        path: String,
    },
    /// Mac → client.
    MediaListing(MediaListing),
    /// Client → Mac: a picture of entry `path` at most `size` pixels on a side: the photo
    /// itself, a movie's poster or a frame of it, a song's album art.
    FetchPicture {
        request: u32,
        path: String,
        size: u16,
    },
    /// Mac → client.
    MediaPicture(MediaPicture),
    /// Client → Mac: play movie or song `path` from `start_ms`, replacing whatever plays; a song
    /// is followed by the rest of its folder's.
    PlayMedia {
        path: String,
        start_ms: u64,
    },
    /// Client → Mac: about playback `session`; ignored for any other.
    ControlMedia {
        session: u32,
        control: MediaControl,
    },
    /// Mac → client.
    MediaStarted(MediaStarted),
    /// Mac → client.
    MediaFrame(MediaFrame),
    /// Mac → client.
    MediaClock(MediaClock),
    /// Mac → client.
    MediaCue(MediaCue),
    /// Mac → client: playback `session` is over; `note` says why when it did not just end.
    MediaEnded {
        session: u32,
        note: String,
    },
    /// Client → Mac, after its hello on every route: the key the headset's Wi-Fi node is known
    /// by. The Mac answers with [`Message::WifiHost`]; over USB it also pairs the key
    /// (docs/ARCHITECTURE.md § Wi-Fi).
    PairWifi {
        key: [u8; 32],
    },
    /// Mac → client: how to reach the Mac over Wi-Fi.
    WifiHost(WifiHost),
}
