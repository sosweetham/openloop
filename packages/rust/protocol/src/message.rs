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
}
