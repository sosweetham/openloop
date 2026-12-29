//! The Quality page, from the Playing page's pill: how movies are streamed and shown, and how
//! the one playing is (docs/ARCHITECTURE.md § Media).

use openloop_protocol::{QualityReason, Resolution, StreamQuality, VideoCodec};

use super::{
    BUTTON, CONTENT_TOP, CONTENT_W, HOVER, LAYOUT, MARGIN, MUTED, ON, Status, Target, WHITE,
    capitalised, contains,
};
use crate::hdr::Transfer;
use crate::media::{BRIGHTNESS, CAPS_KBPS, Intent, Media, Playback, RESOLUTIONS};
use crate::ui::{Canvas, Rect};

/// What a pill on the page sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// An index into [`RESOLUTIONS`].
    Resolution(usize),
    /// An index into [`CAPS_KBPS`].
    Cap(usize),
    /// An index into [`BRIGHTNESS`].
    Brightness(usize),
    MatchRate(bool),
    /// Back to the Playing page.
    Done,
}

const LABEL_W: f32 = 210.0;
const GAP: f32 = 10.0;
const PILL_H: f32 = 52.0;
const ROWS: [&str; 4] = [
    "Resolution",
    "Bitrate cap",
    "HDR brightness",
    "Match frame rate",
];
const STATUS_BASELINE: f32 = 452.0;
const DONE: Rect = (LAYOUT.0 - MARGIN - 150.0, 426.0, 150.0, PILL_H);

fn row_y(row: usize) -> f32 {
    CONTENT_TOP + row as f32 * 70.0
}

/// `count` pills along `row`, after its label.
fn pill(row: usize, index: usize, count: usize) -> Rect {
    let x0 = MARGIN + LABEL_W;
    let width = (CONTENT_W - LABEL_W - GAP * (count as f32 - 1.0)) / count as f32;
    (x0 + index as f32 * (width + GAP), row_y(row), width, PILL_H)
}

/// Every pill, with where it is.
fn choices() -> Vec<(Choice, Rect)> {
    let mut all = Vec::with_capacity(16);
    let n = RESOLUTIONS.len();
    all.extend((0..n).map(|i| (Choice::Resolution(i), pill(0, i, n))));
    let n = CAPS_KBPS.len();
    all.extend((0..n).map(|i| (Choice::Cap(i), pill(1, i, n))));
    let n = BRIGHTNESS.len();
    all.extend((0..n).map(|i| (Choice::Brightness(i), pill(2, i, n))));
    all.push((Choice::MatchRate(true), pill(3, 0, 2)));
    all.push((Choice::MatchRate(false), pill(3, 1, 2)));
    all.push((Choice::Done, DONE));
    all
}

pub(super) fn target_at(at: (f32, f32)) -> Option<Target> {
    choices()
        .into_iter()
        .find(|(_, rect)| contains(*rect, at))
        .map(|(choice, _)| Target::Quality(choice))
}

/// What choosing `choice` asks of the media; none for [`Choice::Done`], which the menu takes.
pub(super) fn intent(choice: Choice, media: &Media) -> Option<Intent> {
    let quality = media.quality().quality;
    match choice {
        Choice::Resolution(i) => Some(Intent::Quality(StreamQuality {
            resolution: RESOLUTIONS.get(i)?.0,
            ..quality
        })),
        Choice::Cap(i) => Some(Intent::Quality(StreamQuality {
            max_kbps: *CAPS_KBPS.get(i)?,
            ..quality
        })),
        Choice::Brightness(i) => Some(Intent::HdrBrightness(i)),
        Choice::MatchRate(on) => Some(Intent::MatchRate(on)),
        Choice::Done => None,
    }
}

fn chosen(choice: Choice, media: &Media) -> bool {
    let settings = media.quality();
    match choice {
        Choice::Resolution(i) => RESOLUTIONS
            .get(i)
            .is_some_and(|(r, _)| *r == settings.quality.resolution),
        Choice::Cap(i) => CAPS_KBPS.get(i) == Some(&settings.quality.max_kbps),
        Choice::Brightness(i) => i == settings.brightness,
        Choice::MatchRate(on) => on == settings.match_rate,
        Choice::Done => false,
    }
}

fn pill_label(choice: Choice) -> String {
    match choice {
        Choice::Resolution(i) => RESOLUTIONS[i].1.to_owned(),
        Choice::Cap(0) => "None".to_owned(),
        Choice::Cap(i) => format!("{} Mb/s", CAPS_KBPS[i] / 1000),
        Choice::Brightness(i) => BRIGHTNESS[i].0.to_owned(),
        Choice::MatchRate(true) => "On".to_owned(),
        Choice::MatchRate(false) => "Off".to_owned(),
        Choice::Done => "Done".to_owned(),
    }
}

pub(super) fn hint(choice: Choice, status: &Status) -> String {
    match choice {
        Choice::Resolution(0) => format!(
            "{} sends the movie as it is, and less when the link or the headset falls behind",
            capitalised(status.computer())
        ),
        Choice::Resolution(1) => "The movie's own pictures, whatever the link".to_owned(),
        Choice::Resolution(i) => format!("At most {} pictures", RESOLUTIONS[i].1),
        Choice::Cap(0) => "No cap on the stream's rate".to_owned(),
        Choice::Cap(i) => format!("The stream at {} Mb/s at most", CAPS_KBPS[i] / 1000),
        Choice::Brightness(i) => format!(
            "HDR movies {} (white at {} cd/m²)",
            BRIGHTNESS[i].0.to_lowercase(),
            BRIGHTNESS[i].1
        ),
        Choice::MatchRate(true) => {
            "The display follows the movie's frame rate, 72 Hz for a film".to_owned()
        }
        Choice::MatchRate(false) => "The display stays at 90 Hz".to_owned(),
        Choice::Done => "Back to the movie".to_owned(),
    }
}

/// The name of `rung`, as the pills give it.
fn rung_name(rung: Resolution) -> &'static str {
    RESOLUTIONS
        .iter()
        .find(|(r, _)| *r == rung)
        .map_or("Original", |(_, name)| name)
}

/// The Playing page's pill: what the wearer asked for, and under Auto what the Mac sends.
pub(super) fn label(media: &Media) -> String {
    let asked = media.quality().quality.resolution;
    let now = media.playback().map(|p| p.video_info.rung);
    match (asked, now) {
        (Resolution::Auto, Some(now)) => format!("Quality · Auto ({})", rung_name(now)),
        (asked, _) => format!("Quality · {}", rung_name(asked)),
    }
}

/// What the playing movie is sent as, and why; `computer` sends it.
fn sent(playback: &Playback, computer: &str) -> String {
    let info = &playback.video_info;
    let mut line = match &playback.video {
        Some(video) => {
            let codec = match video.codec {
                VideoCodec::H264 => "H.264",
                VideoCodec::Hevc => "HEVC",
                VideoCodec::Other(_) => "video",
            };
            format!("{}×{} {codec}", video.width, video.height)
        }
        None => return String::new(),
    };
    match (Transfer::of(&info.color), info.hdr10plus) {
        (Transfer::Pq, true) => line.push_str(" HDR10+"),
        (Transfer::Pq, false) => line.push_str(" HDR10"),
        (Transfer::Hlg, _) => line.push_str(" HLG"),
        (Transfer::Sdr, _) => {}
    }
    line.push_str(if info.transcoded {
        ", re-encoded"
    } else {
        ", as it is"
    });
    if info.kbps > 0 {
        line.push_str(&format!(" · {:.1} Mb/s", info.kbps as f32 / 1000.0));
    }
    let why = match info.reason {
        QualityReason::Chosen => "",
        QualityReason::Undecodable => " · the headset cannot decode the original",
        QualityReason::LinkSlow => " · the link is slow",
        QualityReason::HeadsetBehind => " · the headset fell behind",
        QualityReason::MacBehind => &format!(" · {computer} fell behind"),
        QualityReason::Recovered => " · back up",
        QualityReason::Other(_) => "",
    };
    line.push_str(why);
    line
}

/// How its pictures fared in the last report.
fn fared(playback: &Playback) -> String {
    let Some(h) = playback.health else {
        return String::new();
    };
    format!(
        "Last second: {} shown, {} late, {} passed · {:.1} s buffered · decode {:.0} ms",
        h.shown,
        h.late,
        h.passed,
        h.buffered_ms as f32 / 1000.0,
        h.decode_ms_mean
    )
}

pub(super) fn draw(c: &mut Canvas, media: &Media, status: &Status, hover: Option<Target>) {
    for (row, label) in ROWS.iter().enumerate() {
        let y = row_y(row) + PILL_H / 2.0 + 8.0;
        c.text_fit(MARGIN, y, 22.0, LABEL_W - 16.0, label, MUTED);
    }
    for (choice, (x, y, w, h)) in choices() {
        let fill = match (
            hover == Some(Target::Quality(choice)),
            chosen(choice, media),
        ) {
            (true, _) => HOVER,
            (false, true) => ON,
            (false, false) => BUTTON,
        };
        c.rounded_rect(x, y, w, h, h / 2.0, fill);
        let text = pill_label(choice);
        c.text_centred(x + w / 2.0, y + h / 2.0 + 8.0, 22.0, w - 12.0, &text, WHITE);
    }
    if let Some(playback) = media.playback().filter(|p| p.is_movie()) {
        let room = CONTENT_W - 170.0;
        let sent = sent(playback, status.computer());
        c.text_fit(MARGIN, STATUS_BASELINE, 20.0, room, &sent, WHITE);
        c.text_fit(
            MARGIN,
            STATUS_BASELINE + 30.0,
            20.0,
            room,
            &fared(playback),
            MUTED,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pills_stay_on_the_panel_and_apart() {
        let all = choices();
        for (choice, (x, y, w, h)) in &all {
            assert!(
                *x >= MARGIN - 0.5 && x + w <= LAYOUT.0 - MARGIN + 0.5,
                "{choice:?}"
            );
            assert!(
                *y >= CONTENT_TOP && y + h <= 541.0 - 22.0,
                "{choice:?} above the footer"
            );
        }
        for (i, (a, ra)) in all.iter().enumerate() {
            for (b, rb) in &all[i + 1..] {
                let apart = ra.0 + ra.2 <= rb.0
                    || rb.0 + rb.2 <= ra.0
                    || ra.1 + ra.3 <= rb.1
                    || rb.1 + rb.3 <= ra.1;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn choosing_a_pill_changes_one_setting() {
        let media = Media::default();
        let Some(Intent::Quality(q)) = intent(Choice::Resolution(4), &media) else {
            panic!("a resolution is a quality");
        };
        assert_eq!(q.resolution, Resolution::P1080);
        assert_eq!(q.max_kbps, 0);
        let Some(Intent::Quality(q)) = intent(Choice::Cap(3), &media) else {
            panic!("a cap is a quality");
        };
        assert_eq!((q.resolution, q.max_kbps), (Resolution::Auto, 20_000));
        assert!(matches!(
            intent(Choice::Brightness(2), &media),
            Some(Intent::HdrBrightness(2))
        ));
        assert!(intent(Choice::Done, &media).is_none());
    }
}
