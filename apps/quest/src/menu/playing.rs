//! The Playing page: the movie or song on the Mac, its album art, where it is, and its buttons
//! (docs/ARCHITECTURE.md § Media).

use openloop_protocol::{ClientTime, MediaControl, VideoCodec};

use super::controls::{self, Strip};
use super::files::{draw_picture, film_icon, note_icon, play_triangle};
use super::quality;
use super::{
    BUTTON, HOVER, LAYOUT, MARGIN, MUTED, NOTICE, STOP, STOP_HOVER, Status, Target, Transport,
    WHITE, contains,
};
use crate::media::{Intent, Media, Playback, SKIP_US, VISUALIZERS};
use crate::pictures::Colour;
use crate::pointer;
use crate::ui::{Canvas, Rect, Rgba};

const ART: Rect = (MARGIN, 160.0, 300.0, 300.0);
/// A movie's picture is wide, and the screen's size and curve go below it.
const MOVIE_ART: Rect = (MARGIN, 160.0, 300.0, 169.0);
const TEXT_X: f32 = MARGIN + 328.0;
const TEXT_W: f32 = LAYOUT.0 - MARGIN - TEXT_X;
const BAR_Y: f32 = 352.0;
/// Where pointing seeks: the bar and a little above and below it.
pub(super) const PROGRESS: Rect = (TEXT_X, BAR_Y - 18.0, TEXT_W, 44.0);
const ROW_Y: f32 = 406.0;
/// Where the visualizer's switch goes for a song, at the end of its buttons.
const SIDE_X: f32 = TEXT_X + 368.0;
const TITLE_BASELINE: f32 = 198.0;
/// The details' baseline under a title alone, as a movie's is.
const DETAILS_UNDER_TITLE: f32 = TITLE_BASELINE + 40.0;

/// To the movie's Tracks page, beside the theatre's switch.
pub(super) const TRACKS_PILL: Rect = (TEXT_X + 316.0, DETAILS_UNDER_TITLE + 24.0, 268.0, 56.0);
/// To the movie's Quality page, at the end of its buttons.
pub(super) const QUALITY_PILL: Rect = (SIDE_X, ROW_Y + 14.0, LAYOUT.0 - MARGIN - SIDE_X, 56.0);

/// A movie's screen controls: the steppers under its picture, and the theatre's switch under its
/// title, well away from Stop.
pub(super) fn strip() -> Strip {
    let pill = |y: f32| (MARGIN, y, ART.2, 56.0);
    Strip {
        size: pill(ROW_Y - 62.0),
        curve: pill(ROW_Y + 14.0),
        theatre: (TEXT_X, DETAILS_UNDER_TITLE + 24.0, ART.2, 56.0),
        radius: 28.0,
    }
}

/// The buttons a movie or a song has, with where they are.
pub(super) fn buttons(movie: bool) -> Vec<(Transport, Rect)> {
    let round = |x: f32, d: f32| (TEXT_X + x, ROW_Y + (84.0 - d) / 2.0, d, d);
    let mut row = if movie {
        vec![(Transport::Back, round(0.0, 72.0))]
    } else {
        vec![(Transport::Previous, round(0.0, 72.0))]
    };
    row.push((Transport::PlayPause, round(88.0, 84.0)));
    row.push(if movie {
        (Transport::Forward, round(188.0, 72.0))
    } else {
        (Transport::Next, round(188.0, 72.0))
    });
    row.push((Transport::Stop, round(276.0, 72.0)));
    if !movie {
        row.push((
            Transport::Visualizer,
            (SIDE_X, ROW_Y + 14.0, LAYOUT.0 - MARGIN - SIDE_X, 56.0),
        ));
    }
    row
}

/// The share of the playback at `x` along the bar.
pub(super) fn share_at(x: f32) -> f32 {
    ((x - PROGRESS.0) / PROGRESS.2).clamp(0.0, 1.0)
}

/// What a button asks of the media; the visualizer's is the headset's own.
pub(super) fn intent(transport: Transport, media: &Media) -> Option<Intent> {
    let playback = media.playback()?;
    let control = |c| Some(Intent::Control(c));
    match transport {
        Transport::Previous => control(MediaControl::Previous),
        Transport::Next => control(MediaControl::Next),
        Transport::Stop => control(MediaControl::Stop),
        Transport::Back => Some(Intent::Skip(-SKIP_US)),
        Transport::Forward => Some(Intent::Skip(SKIP_US)),
        Transport::PlayPause if playback.paused() => control(MediaControl::Resume),
        Transport::PlayPause => control(MediaControl::Pause),
        Transport::Visualizer => None,
    }
}

pub(super) fn target_at(media: &Media, at: (f32, f32)) -> Option<Target> {
    let playback = media.playback()?;
    if playback.duration_us > 0 && contains(PROGRESS, at) {
        return Some(Target::Progress);
    }
    if playback.is_movie()
        && let Some(target) = strip().target_at(at)
    {
        return Some(target);
    }
    if playback.is_movie() && contains(TRACKS_PILL, at) {
        return Some(Target::OpenTracks);
    }
    if playback.is_movie() && contains(QUALITY_PILL, at) {
        return Some(Target::OpenQuality);
    }
    buttons(playback.is_movie())
        .into_iter()
        .find(|(_, rect)| contains(*rect, at))
        .map(|(transport, _)| Target::Transport(transport))
}

pub(super) fn hint(media: &Media, status: &Status, target: Target) -> Option<String> {
    let playback = media.playback()?;
    let seconds = SKIP_US / 1_000_000;
    let text = match target {
        Target::Progress => "Pull to go to this point".to_owned(),
        Target::Transport(Transport::Previous) => "The previous song, or this one again".into(),
        Target::Transport(Transport::Next) => "The next song".into(),
        Target::Transport(Transport::Back) => format!("Back {seconds} seconds"),
        Target::Transport(Transport::Forward) => format!("Forward {seconds} seconds"),
        Target::Transport(Transport::PlayPause) if playback.paused() => "Resume".into(),
        Target::Transport(Transport::PlayPause) => "Pause".into(),
        Target::Transport(Transport::Stop) => format!("Stop {}", playback.title),
        Target::Transport(Transport::Visualizer) => {
            let next = VISUALIZERS[(status.visualizer + 1) % VISUALIZERS.len()];
            format!("Switch the visualizer to {next}")
        }
        Target::Screen(control) => controls::hint(control, status),
        Target::OpenTracks => "Choose the sound and the subtitles".into(),
        Target::OpenQuality => "Choose how large a picture the Mac sends".into(),
        _ => return None,
    };
    Some(text)
}

pub(super) fn draw(
    c: &mut Canvas,
    media: &Media,
    status: &Status,
    hover: Option<Target>,
    now: ClientTime,
) {
    let Some(playback) = media.playback() else {
        return;
    };
    draw_art(c, playback);
    let mut baseline = TITLE_BASELINE;
    c.text_fit(TEXT_X, baseline, 36.0, TEXT_W, &playback.title, WHITE);
    for (size, line) in [(26.0, &playback.artist), (22.0, &playback.album)] {
        if !line.is_empty() {
            baseline += size + 12.0;
            c.text_fit(TEXT_X, baseline, size, TEXT_W, line, MUTED);
        }
    }
    let about = match (&playback.video, playback.tracks) {
        (Some(video), _) => {
            let codec = match video.codec {
                VideoCodec::H264 => " · H.264",
                VideoCodec::Hevc => " · HEVC",
                VideoCodec::Other(_) => "",
            };
            format!("Movie · {}×{}{codec}", video.width, video.height)
        }
        (None, 0) => String::new(),
        (None, tracks) => format!("Song {} of {tracks} in its folder", playback.track),
    };
    let about_baseline = if baseline == TITLE_BASELINE {
        DETAILS_UNDER_TITLE
    } else {
        312.0
    };
    c.text_fit(TEXT_X, about_baseline, 20.0, TEXT_W, &about, MUTED);
    draw_progress(c, playback, hover, now);
    for (transport, rect) in buttons(playback.is_movie()) {
        draw_button(c, transport, rect, hover, playback, status);
    }
    if playback.is_movie() {
        strip().draw(c, status, hover, 22.0);
        let quality = format!("Quality · {}", quality::name(media.quality().resolution));
        for (target, rect, label) in [
            (Target::OpenTracks, TRACKS_PILL, "Audio & subtitles"),
            (Target::OpenQuality, QUALITY_PILL, quality.as_str()),
        ] {
            let (x, y, w, h) = rect;
            let fill = if hover == Some(target) { HOVER } else { BUTTON };
            c.rounded_rect(x, y, w, h, h / 2.0, fill);
            c.text_centred(x + w / 2.0, y + 36.0, 22.0, w - 24.0, label, WHITE);
        }
    }
}

fn draw_art(c: &mut Canvas, playback: &Playback) {
    let area = if playback.is_movie() { MOVIE_ART } else { ART };
    let (x, y, w, h) = area;
    if let Some(art) = &playback.art {
        draw_picture(c, area, art, true);
        return;
    }
    c.rounded_rect(x, y, w, h, 20.0, ink(playback.palette[0], 0.3));
    let middle = (x + w / 2.0, y + h / 2.0);
    let glow = w.min(h) * 0.36;
    let (gx, gy) = middle;
    c.rounded_rect(
        gx - glow,
        gy - glow,
        2.0 * glow,
        2.0 * glow,
        glow,
        ink(playback.palette[1], 0.45),
    );
    if playback.is_movie() {
        film_icon(c, middle, 110.0);
    } else {
        note_icon(c, middle, 150.0, WHITE);
    }
}

/// A palette colour at `level` of its brightness, as the canvas takes it.
fn ink(colour: Colour, level: f32) -> Rgba {
    let [r, g, b] = colour.map(|linear| pointer::to_srgb(linear * level));
    [r, g, b, 255]
}

fn draw_progress(c: &mut Canvas, playback: &Playback, hover: Option<Target>, now: ClientTime) {
    let position = playback.position_us(now);
    let length = playback.duration_us;
    let share = if length > 0 {
        (position as f32 / length as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    c.rounded_rect(TEXT_X, BAR_Y - 4.0, TEXT_W, 8.0, 4.0, [52, 58, 70, 255]);
    if length > 0 {
        c.rounded_rect(TEXT_X, BAR_Y - 4.0, TEXT_W * share, 8.0, 4.0, HOVER);
        let knob = if hover == Some(Target::Progress) {
            11.0
        } else {
            8.0
        };
        let kx = TEXT_X + TEXT_W * share;
        c.rounded_rect(kx - knob, BAR_Y - knob, 2.0 * knob, 2.0 * knob, knob, WHITE);
    }
    let baseline = BAR_Y + 36.0;
    c.text(TEXT_X, baseline, 20.0, &clock_text(position), MUTED);
    let total = if length > 0 {
        clock_text(length)
    } else {
        "--:--".to_owned()
    };
    let width = c.measure(20.0, &total);
    c.text(TEXT_X + TEXT_W - width, baseline, 20.0, &total, MUTED);
    if playback.paused() {
        let middle = TEXT_X + TEXT_W / 2.0;
        c.text_centred(middle, baseline, 20.0, 200.0, "Paused", NOTICE);
    }
}

/// `us` as minutes and seconds, with hours when there are any.
pub(super) fn clock_text(us: i64) -> String {
    let s = us.max(0) / 1_000_000;
    let (hours, minutes, seconds) = (s / 3600, s / 60 % 60, s % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn draw_button(
    c: &mut Canvas,
    transport: Transport,
    rect: Rect,
    hover: Option<Target>,
    playback: &Playback,
    status: &Status,
) {
    let (x, y, w, h) = rect;
    let hovered = hover == Some(Target::Transport(transport));
    let fill = match (transport, hovered) {
        (Transport::Stop, true) => STOP_HOVER,
        (Transport::Stop, false) => STOP,
        (_, true) => HOVER,
        (_, false) => BUTTON,
    };
    c.rounded_rect(x, y, w, h, h / 2.0, fill);
    let middle = (x + w / 2.0, y + h / 2.0);
    let (mx, my) = middle;
    match transport {
        Transport::PlayPause if playback.paused() => play_triangle(c, (mx + 3.0, my), 26.0, WHITE),
        Transport::PlayPause => {
            c.rounded_rect(mx - 13.0, my - 15.0, 9.0, 30.0, 2.0, WHITE);
            c.rounded_rect(mx + 4.0, my - 15.0, 9.0, 30.0, 2.0, WHITE);
        }
        Transport::Stop => c.rounded_rect(mx - 11.0, my - 11.0, 22.0, 22.0, 3.0, WHITE),
        Transport::Next => {
            play_triangle(c, (mx - 3.0, my), 20.0, WHITE);
            c.rounded_rect(mx + 8.0, my - 12.0, 6.0, 24.0, 1.5, WHITE);
        }
        Transport::Previous => {
            c.rounded_rect(mx - 14.0, my - 12.0, 6.0, 24.0, 1.5, WHITE);
            c.polygon(
                &[(mx + 9.0, my - 12.0), (mx - 6.0, my), (mx + 9.0, my + 12.0)],
                WHITE,
            );
        }
        Transport::Back | Transport::Forward => {
            let sign = if transport == Transport::Back {
                "−"
            } else {
                "+"
            };
            let label = format!("{sign}{}", SKIP_US / 1_000_000);
            c.text_centred(mx, my + 9.0, 26.0, w - 8.0, &label, WHITE);
        }
        Transport::Visualizer => {
            let name = VISUALIZERS[status.visualizer % VISUALIZERS.len()];
            let label = format!("Visualizer · {name}");
            c.text_centred(mx, my + 8.0, 22.0, w - 20.0, &label, WHITE);
        }
    }
}
