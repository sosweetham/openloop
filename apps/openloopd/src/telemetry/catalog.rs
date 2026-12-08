//! Every series `openloopd` records, by track. A row of a track holds one value per series of
//! that track, in this order; ids are the contract with the desktop app and with chunks written
//! by other builds, so an id is never reused for another meaning.

use std::sync::OnceLock;

use openloop_control::{SeriesGroup, SeriesInfo, TrackInfo};

/// The tracks, in the order chunks and the live window index them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Track {
    /// Counters, rates and latencies, sampled at [`SCALAR_HZ`].
    Scalars,
    /// Head and controller poses and input, sampled at [`POSE_HZ`].
    Poses,
    /// The headset's own `ClientStats`, one row per report (about 1 Hz).
    Headset,
}

pub const SCALAR_HZ: u32 = 10;
pub const POSE_HZ: u32 = 30;

impl Track {
    pub const ALL: [Track; 3] = [Track::Scalars, Track::Poses, Track::Headset];

    pub fn id(self) -> &'static str {
        match self {
            Track::Scalars => "scalars",
            Track::Poses => "poses",
            Track::Headset => "headset",
        }
    }

    pub fn rate_hz(self) -> f32 {
        match self {
            Track::Scalars => SCALAR_HZ as f32,
            Track::Poses => POSE_HZ as f32,
            Track::Headset => 0.0,
        }
    }

    pub fn from_id(id: &str) -> Option<Track> {
        Track::ALL.into_iter().find(|t| t.id() == id)
    }

    pub fn series(self) -> &'static [Series] {
        &catalog()[self as usize]
    }

    pub fn width(self) -> usize {
        self.series().len()
    }

    /// Where series `id` sits in a row of this track.
    pub fn column(self, id: &str) -> Option<usize> {
        self.series().iter().position(|s| s.id == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub id: String,
    pub name: String,
    pub unit: &'static str,
    pub group: SeriesGroup,
}

fn series(id: &str, name: &str, unit: &'static str, group: SeriesGroup) -> Series {
    Series {
        id: id.to_owned(),
        name: name.to_owned(),
        unit,
        group,
    }
}

/// The scalars' columns. `sample` fills a row by these indices.
pub mod scalar {
    pub const LINK_UP: usize = 0;
    pub const LINK_ROUTE: usize = 1;
    pub const RTT: usize = 2;
    pub const RTT_BEST: usize = 3;
    pub const OFFSET_DRIFT: usize = 4;
    pub const TX_URGENT: usize = 5;
    pub const TX_AUDIO: usize = 6;
    pub const TX_VIDEO: usize = 7;
    pub const TX_MBPS: usize = 8;
    pub const RX: usize = 9;
    pub const QUEUE_MAX: usize = 10;
    pub const STALLS: usize = 11;
    pub const WAIT_MAX: usize = 12;
    pub const WRITE_MEAN: usize = 13;
    pub const WRITE_MAX: usize = 14;
    pub const SUBMITTED: usize = 15;
    pub const SENT: usize = 16;
    pub const KEYFRAMES: usize = 17;
    pub const BITRATE: usize = 18;
    pub const DROPPED: usize = 19;
    pub const DROPPED_STALE: usize = 20;
    pub const DROPPED_AWAITING_KEYFRAME: usize = 21;
    pub const DROPPED_NO_HEADSET: usize = 22;
    pub const LOST_BEFORE: usize = 23;
    pub const START_TO_ENCODED: usize = 24;
    pub const START_TO_ENCODED_MAX: usize = 25;
    pub const FRAME_INTERVAL: usize = 26;
    pub const FRAME_INTERVAL_MAX: usize = 27;
    pub const QUEUED: usize = 28;
    pub const SEND: usize = 29;
    pub const SEND_MAX: usize = 30;
    pub const HEADROOM: usize = 31;
    pub const KEYFRAME_REQUESTS: usize = 32;
    pub const SESSIONS: usize = 33;
    pub const SESSIONS_RUNNING: usize = 34;
    pub const FOREGROUND: usize = 35;
    pub const AUDIO_PACKETS: usize = 36;
    pub const AUDIO_DROPPED: usize = 37;
    pub const AUDIO_OVERRUN: usize = 38;
    pub const TRACKING_RATE: usize = 39;
    pub const TRACKING_AGE: usize = 40;
    pub const TRACKING_LEAD: usize = 41;
    pub const TRACKING_LIVE: usize = 42;
    pub const WIDTH: usize = 43;
}

fn scalars() -> Vec<Series> {
    use SeriesGroup::{Audio, Link, Tracking, Video};
    let list = vec![
        series("link.up", "Headset linked", "", Link),
        series(
            "link.route",
            "Route (1 adb, 2 USB networking, 3 Wi-Fi)",
            "",
            Link,
        ),
        series("link.rtt_ms", "Clock ping round trip", "ms", Link),
        series(
            "link.rtt_best_ms",
            "Round trip of the clock mapping",
            "ms",
            Link,
        ),
        series(
            "clock.offset_drift_us",
            "Clock offset drift since the link came up",
            "us",
            Link,
        ),
        series(
            "link.tx_urgent_bps",
            "Sent: control, pings, haptics",
            "B/s",
            Link,
        ),
        series("link.tx_audio_bps", "Sent: audio", "B/s", Link),
        series("link.tx_video_bps", "Sent: video and icons", "B/s", Link),
        series("link.tx_mbps", "Sent, all lanes", "Mbit/s", Link),
        series("link.rx_bps", "Received from the headset", "B/s", Link),
        series(
            "link.queue_max",
            "Most senders queued for the link",
            "",
            Link,
        ),
        series("link.stalls_ps", "Writes blocked over 5 ms", "/s", Link),
        series("link.wait_max_ms", "Longest wait for the link", "ms", Link),
        series("link.write_ms", "Socket write time, mean", "ms", Link),
        series("link.write_max_ms", "Socket write time, max", "ms", Link),
        series(
            "video.submitted_fps",
            "Frames from the app in front",
            "fps",
            Video,
        ),
        series("video.sent_fps", "Frames sent to the headset", "fps", Video),
        series("video.keyframes_ps", "Keyframes sent", "/s", Video),
        series("video.bitrate_mbps", "Video bitrate", "Mbit/s", Video),
        series(
            "video.dropped_fps",
            "Frames dropped before sending",
            "fps",
            Video,
        ),
        series(
            "video.dropped_stale_fps",
            "Dropped: too late to show",
            "fps",
            Video,
        ),
        series(
            "video.dropped_awaiting_keyframe_fps",
            "Dropped: waiting for a keyframe",
            "fps",
            Video,
        ),
        series(
            "video.dropped_no_headset_fps",
            "Dropped: no headset ready",
            "fps",
            Video,
        ),
        series(
            "video.lost_before_openloopd_fps",
            "Frames the app's stream skipped",
            "fps",
            Video,
        ),
        series(
            "video.start_to_encoded_ms",
            "Frame start to encoded, mean",
            "ms",
            Video,
        ),
        series(
            "video.start_to_encoded_max_ms",
            "Frame start to encoded, max",
            "ms",
            Video,
        ),
        series(
            "video.frame_interval_ms",
            "Between encoded frames, mean",
            "ms",
            Video,
        ),
        series(
            "video.frame_interval_max_ms",
            "Between encoded frames, max",
            "ms",
            Video,
        ),
        series("video.queued_ms", "Encoded to forwarded", "ms", Video),
        series("video.send_ms", "Forwarding to sent, mean", "ms", Video),
        series("video.send_max_ms", "Forwarding to sent, max", "ms", Video),
        series("video.headroom_ms", "Sent to display time", "ms", Video),
        series(
            "video.keyframe_requests_ps",
            "Keyframes the headset asked for",
            "/s",
            Video,
        ),
        series("sessions.count", "App sessions", "", Video),
        series("sessions.running", "App sessions running", "", Video),
        series(
            "sessions.foreground",
            "Session in front (0 none)",
            "",
            Video,
        ),
        series("audio.packets_ps", "Audio packets sent", "/s", Audio),
        series(
            "audio.dropped_ps",
            "Audio packets with no headset",
            "/s",
            Audio,
        ),
        series(
            "audio.overrun_frames_ps",
            "Captured frames lost to overruns",
            "/s",
            Audio,
        ),
        series("tracking.rate_hz", "Tracking samples", "Hz", Tracking),
        series(
            "tracking.age_ms",
            "Since the latest sample arrived",
            "ms",
            Tracking,
        ),
        series(
            "tracking.lead_ms",
            "Sample time ahead of its arrival",
            "ms",
            Tracking,
        ),
        series("tracking.live", "Tracking arriving", "", Tracking),
    ];
    debug_assert_eq!(list.len(), scalar::WIDTH);
    list
}

/// What each tracked body contributes to a pose row, in order.
pub const POSE_FIELDS: [(&str, &str, &str); 10] = [
    ("x", "x", "m"),
    ("y", "y", "m"),
    ("z", "z", "m"),
    ("qx", "quaternion x", ""),
    ("qy", "quaternion y", ""),
    ("qz", "quaternion z", ""),
    ("qw", "quaternion w", ""),
    ("yaw", "yaw", "deg"),
    ("pitch", "pitch", "deg"),
    ("roll", "roll", "deg"),
];

/// The bodies, in row order: the head, then each hand's grip and aim.
pub const BODIES: [(&str, &str); 5] = [
    ("head", "Head"),
    ("left.grip", "Left grip"),
    ("left.aim", "Left aim"),
    ("right.grip", "Right grip"),
    ("right.aim", "Right aim"),
];

/// Each hand's input after the poses, in order.
pub const INPUT_FIELDS: [(&str, &str, &str); 7] = [
    ("active", "tracked", ""),
    ("trigger", "trigger", ""),
    ("squeeze", "squeeze", ""),
    ("stick_x", "thumbstick x", ""),
    ("stick_y", "thumbstick y", ""),
    ("buttons", "buttons (bits)", ""),
    ("touches", "touches (bits)", ""),
];

pub const HANDS: [(&str, &str); 2] = [("left", "Left"), ("right", "Right")];

fn poses() -> Vec<Series> {
    let mut list = Vec::new();
    for (body, body_name) in BODIES {
        for (field, field_name, unit) in POSE_FIELDS {
            list.push(series(
                &format!("{body}.{field}"),
                &format!("{body_name} {field_name}"),
                unit,
                SeriesGroup::Tracking,
            ));
        }
    }
    for (hand, hand_name) in HANDS {
        for (field, field_name, unit) in INPUT_FIELDS {
            list.push(series(
                &format!("{hand}.{field}"),
                &format!("{hand_name} {field_name}"),
                unit,
                SeriesGroup::Tracking,
            ));
        }
    }
    list
}

fn headset() -> Vec<Series> {
    use SeriesGroup::Headset;
    [
        ("headset.received_fps", "Frames received", "fps"),
        ("headset.decoded_fps", "Frames decoded", "fps"),
        ("headset.displayed_fps", "Frames displayed", "fps"),
        ("headset.skipped_fps", "Dropped before decoding", "fps"),
        (
            "headset.superseded_fps",
            "Decoded but never displayed",
            "fps",
        ),
        (
            "headset.late_fps",
            "Displayed after their display time",
            "fps",
        ),
        ("headset.decode_ms", "Decode time, mean", "ms"),
        ("headset.decode_max_ms", "Decode time, max", "ms"),
        (
            "headset.lateness_ms",
            "Shown minus meant display time, mean",
            "ms",
        ),
        (
            "headset.lateness_max_ms",
            "Shown minus meant display time, max",
            "ms",
        ),
        (
            "headset.decode_queue_max",
            "Most frames waiting to decode",
            "",
        ),
        ("headset.rx_mbps", "Received", "Mbit/s"),
        ("headset.render_fps", "Display frames run", "fps"),
        (
            "headset.display_period_ms",
            "Predicted display period",
            "ms",
        ),
        (
            "headset.frame_interval_ms",
            "Between display frames, mean",
            "ms",
        ),
        (
            "headset.frame_interval_max_ms",
            "Between display frames, max",
            "ms",
        ),
        ("headset.missed_fps", "Display frames missed", "fps"),
        ("headset.audio_packets_ps", "Audio packets played", "/s"),
        ("headset.audio_late_ps", "Audio packets late", "/s"),
        ("headset.audio_lost_ps", "Audio packets lost", "/s"),
        ("headset.audio_dropouts_ps", "Audio dropouts", "/s"),
        ("headset.audio_underruns_ps", "Audio output underruns", "/s"),
        ("headset.audio_buffered_ms", "Audio buffered", "ms"),
        ("headset.battery_percent", "Battery", "%"),
        ("headset.charging", "Charging", ""),
        (
            "headset.thermal_status",
            "Thermal status (0 none ... 6 shutdown)",
            "",
        ),
        (
            "headset.route",
            "Route (1 adb, 2 USB networking, 3 Wi-Fi)",
            "",
        ),
    ]
    .into_iter()
    .map(|(id, name, unit)| series(id, name, unit, Headset))
    .collect()
}

fn catalog() -> &'static [Vec<Series>; 3] {
    static CATALOG: OnceLock<[Vec<Series>; 3]> = OnceLock::new();
    CATALOG.get_or_init(|| [scalars(), poses(), headset()])
}

pub fn tracks() -> Vec<TrackInfo> {
    Track::ALL
        .iter()
        .map(|t| TrackInfo {
            id: t.id().to_owned(),
            rate_hz: t.rate_hz(),
        })
        .collect()
}

pub fn infos() -> Vec<SeriesInfo> {
    Track::ALL
        .iter()
        .flat_map(|&track| {
            track.series().iter().map(move |s| SeriesInfo {
                id: s.id.clone(),
                name: s.name.clone(),
                unit: s.unit.to_owned(),
                group: s.group,
                track: track.id().to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_scalar_columns_are_the_series_they_name() {
        use scalar::*;
        let named = [
            (LINK_UP, "link.up"),
            (LINK_ROUTE, "link.route"),
            (RTT, "link.rtt_ms"),
            (RTT_BEST, "link.rtt_best_ms"),
            (OFFSET_DRIFT, "clock.offset_drift_us"),
            (TX_URGENT, "link.tx_urgent_bps"),
            (TX_AUDIO, "link.tx_audio_bps"),
            (TX_VIDEO, "link.tx_video_bps"),
            (TX_MBPS, "link.tx_mbps"),
            (RX, "link.rx_bps"),
            (QUEUE_MAX, "link.queue_max"),
            (STALLS, "link.stalls_ps"),
            (WAIT_MAX, "link.wait_max_ms"),
            (WRITE_MEAN, "link.write_ms"),
            (WRITE_MAX, "link.write_max_ms"),
            (SUBMITTED, "video.submitted_fps"),
            (SENT, "video.sent_fps"),
            (KEYFRAMES, "video.keyframes_ps"),
            (BITRATE, "video.bitrate_mbps"),
            (DROPPED, "video.dropped_fps"),
            (DROPPED_STALE, "video.dropped_stale_fps"),
            (
                DROPPED_AWAITING_KEYFRAME,
                "video.dropped_awaiting_keyframe_fps",
            ),
            (DROPPED_NO_HEADSET, "video.dropped_no_headset_fps"),
            (LOST_BEFORE, "video.lost_before_openloopd_fps"),
            (START_TO_ENCODED, "video.start_to_encoded_ms"),
            (START_TO_ENCODED_MAX, "video.start_to_encoded_max_ms"),
            (FRAME_INTERVAL, "video.frame_interval_ms"),
            (FRAME_INTERVAL_MAX, "video.frame_interval_max_ms"),
            (QUEUED, "video.queued_ms"),
            (SEND, "video.send_ms"),
            (SEND_MAX, "video.send_max_ms"),
            (HEADROOM, "video.headroom_ms"),
            (KEYFRAME_REQUESTS, "video.keyframe_requests_ps"),
            (SESSIONS, "sessions.count"),
            (SESSIONS_RUNNING, "sessions.running"),
            (FOREGROUND, "sessions.foreground"),
            (AUDIO_PACKETS, "audio.packets_ps"),
            (AUDIO_DROPPED, "audio.dropped_ps"),
            (AUDIO_OVERRUN, "audio.overrun_frames_ps"),
            (TRACKING_RATE, "tracking.rate_hz"),
            (TRACKING_AGE, "tracking.age_ms"),
            (TRACKING_LEAD, "tracking.lead_ms"),
            (TRACKING_LIVE, "tracking.live"),
        ];
        assert_eq!(named.len(), WIDTH);
        for (column, id) in named {
            assert_eq!(Track::Scalars.series()[column].id, id);
        }
    }

    #[test]
    fn every_id_is_unique_and_names_its_track() {
        let infos = infos();
        let ids: HashSet<&str> = infos.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids.len(), infos.len(), "an id names one series");
        assert_eq!(Track::Scalars.width(), scalar::WIDTH);
        assert_eq!(Track::Scalars.column("link.rtt_ms"), Some(scalar::RTT));
        assert_eq!(
            Track::Scalars.column("tracking.live"),
            Some(scalar::TRACKING_LIVE)
        );
        assert_eq!(
            Track::Poses.width(),
            BODIES.len() * POSE_FIELDS.len() + HANDS.len() * INPUT_FIELDS.len()
        );
        assert_eq!(Track::Poses.column("head.yaw"), Some(7));
        assert_eq!(
            Track::Poses.column("right.touches"),
            Some(Track::Poses.width() - 1)
        );
        for info in &infos {
            let track = Track::from_id(&info.track).unwrap();
            assert!(track.column(&info.id).is_some(), "{}", info.id);
            assert!(!info.name.is_empty());
        }
        assert!(
            infos
                .iter()
                .filter(|s| s.track == "headset")
                .all(|s| s.group == SeriesGroup::Headset)
        );
    }
}
