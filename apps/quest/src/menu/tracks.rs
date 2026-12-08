//! The movie's Tracks page, from the Playing page's pill: its sounds and subtitles side by side,
//! with Off, forced-only, how the sound is mixed down and when subtitles show by themselves
//! (docs/ARCHITECTURE.md § Media, Tracks).

use openloop_protocol::{
    AudioMix, MediaTrack, NO_TRACK, SubtitlePolicy, TrackChoice, language, track_flag,
};

use super::{
    BUTTON, CONTENT_TOP, CONTENT_W, DISABLED_INK, GAP, HOVER, MARGIN, MUTED, NOTICE, ON, Target,
    WHITE, contains,
};
use crate::media::{Intent, Media, Playback};
use crate::ui::{Canvas, Rect};

/// Rows of each column on one page.
pub(super) const ROWS: usize = 5;
const ROW_H: f32 = 52.0;
const HEADER_H: f32 = 44.0;
const COLUMN_W: f32 = (CONTENT_W - GAP) / 2.0;
const LIST_TOP: f32 = CONTENT_TOP + HEADER_H;
const SETTINGS_Y: f32 = LIST_TOP + ROWS as f32 * ROW_H + 10.0;
const PILL_H: f32 = 48.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Sound,
    Subtitles,
}

/// What on the page the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Sound(u32),
    /// A track's id, or [`NO_TRACK`] for Off.
    Subtitle(u32),
    ForcedOnly,
    Mix,
    Policy,
    Page(Column, i8),
}

fn column_x(column: Column) -> f32 {
    match column {
        Column::Sound => MARGIN,
        Column::Subtitles => MARGIN + COLUMN_W + GAP,
    }
}

fn row_rect(column: Column, row: usize) -> Rect {
    (
        column_x(column),
        LIST_TOP + row as f32 * ROW_H,
        COLUMN_W,
        ROW_H - 6.0,
    )
}

fn pager_rect(column: Column, step: i8) -> Rect {
    let right = column_x(column) + COLUMN_W;
    let x = if step < 0 {
        right - 100.0
    } else {
        right - 48.0
    };
    (x, CONTENT_TOP, 48.0, 36.0)
}

fn forced_rect() -> Rect {
    (
        column_x(Column::Subtitles) + 126.0,
        CONTENT_TOP,
        140.0,
        36.0,
    )
}

fn mix_rect() -> Rect {
    (column_x(Column::Sound), SETTINGS_Y, COLUMN_W, PILL_H)
}

fn policy_rect() -> Rect {
    (column_x(Column::Subtitles), SETTINGS_Y, COLUMN_W, PILL_H)
}

/// The rows of a column: its tracks, and Off first for subtitles.
fn rows(playback: &Playback, column: Column) -> Vec<Option<&MediaTrack>> {
    let Some(tracks) = &playback.streams else {
        return Vec::new();
    };
    match column {
        Column::Sound => tracks.audio.iter().map(Some).collect(),
        Column::Subtitles => std::iter::once(None)
            .chain(tracks.subtitles.iter().map(Some))
            .collect(),
    }
}

pub(super) fn pages(playback: &Playback, column: Column) -> usize {
    rows(playback, column).len().div_ceil(ROWS).max(1)
}

/// The column's rows on its page `page`, with where they go.
fn on_page(
    playback: &Playback,
    column: Column,
    page: usize,
) -> impl Iterator<Item = (Option<&MediaTrack>, Rect)> {
    rows(playback, column)
        .into_iter()
        .skip(page * ROWS)
        .take(ROWS)
        .enumerate()
        .map(move |(row, track)| (track, row_rect(column, row)))
}

pub(super) fn target_at(media: &Media, page: [usize; 2], at: (f32, f32)) -> Option<Target> {
    let playback = media.playback()?;
    playback.streams.as_ref()?;
    let hit = |hit| Some(Target::Track(hit));
    for (column, page) in [(Column::Sound, page[0]), (Column::Subtitles, page[1])] {
        for (track, rect) in on_page(playback, column, page) {
            if contains(rect, at) {
                let id = track.map_or(NO_TRACK, |t| t.id);
                return hit(match column {
                    Column::Sound => Hit::Sound(id),
                    Column::Subtitles => Hit::Subtitle(id),
                });
            }
        }
        if pages(playback, column) > 1 {
            for step in [-1, 1] {
                if contains(pager_rect(column, step), at) {
                    return hit(Hit::Page(column, step));
                }
            }
        }
    }
    if contains(forced_rect(), at) {
        return hit(Hit::ForcedOnly);
    }
    if contains(mix_rect(), at) {
        return hit(Hit::Mix);
    }
    if contains(policy_rect(), at) {
        return hit(Hit::Policy);
    }
    None
}

fn next_mix(mix: AudioMix) -> AudioMix {
    match mix {
        AudioMix::Standard => AudioMix::Night,
        AudioMix::Night => AudioMix::Dialogue,
        _ => AudioMix::Standard,
    }
}

fn next_policy(policy: SubtitlePolicy) -> SubtitlePolicy {
    match policy {
        SubtitlePolicy::Foreign => SubtitlePolicy::Always,
        SubtitlePolicy::Always => SubtitlePolicy::ForcedOnly,
        SubtitlePolicy::ForcedOnly => SubtitlePolicy::Off,
        _ => SubtitlePolicy::Foreign,
    }
}

fn mix_name(mix: AudioMix) -> &'static str {
    match mix {
        AudioMix::Night => "Night",
        AudioMix::Dialogue => "Clear dialogue",
        _ => "Standard",
    }
}

fn policy_name(policy: SubtitlePolicy) -> &'static str {
    match policy {
        SubtitlePolicy::Always => "Always",
        SubtitlePolicy::ForcedOnly => "Forced only",
        SubtitlePolicy::Off => "Never",
        _ => "Foreign speech",
    }
}

fn usable(track: Option<&MediaTrack>) -> bool {
    track.is_none_or(|t| t.flags & track_flag::UNSUPPORTED == 0)
}

/// What choosing `hit` asks of the media; a page turn is the menu's own and gives `None`.
pub(super) fn intent(hit: Hit, media: &Media) -> Option<Intent> {
    let playback = media.playback()?;
    let current = playback.choice()?;
    let choice = match hit {
        Hit::Sound(id) if usable(playback.track(id)) => TrackChoice {
            audio: id,
            ..current
        },
        Hit::Subtitle(NO_TRACK) => TrackChoice {
            subtitle: NO_TRACK,
            ..current
        },
        Hit::Subtitle(id) if usable(playback.track(id)) => TrackChoice {
            subtitle: id,
            // A track chosen by hand is shown whole.
            forced_only: false,
            ..current
        },
        Hit::ForcedOnly if current.subtitle != NO_TRACK => TrackChoice {
            forced_only: !current.forced_only,
            ..current
        },
        Hit::Mix => TrackChoice {
            mix: next_mix(current.mix),
            ..current
        },
        Hit::Policy => return Some(Intent::Subtitles(next_policy(media.policy()))),
        _ => return None,
    };
    (choice != current).then_some(Intent::Tracks(choice))
}

/// The track's language as the wearer reads it.
fn language_of(track: &MediaTrack) -> String {
    if !language::is_known(&track.language) {
        return "Unknown language".into();
    }
    language::name(&track.language).map_or_else(|| track.language.clone(), str::to_owned)
}

fn codec_name(codec: &str) -> &str {
    match codec {
        "truehd" => "TrueHD",
        "eac3" => "DD+",
        "ac3" => "DD",
        "dts" => "DTS",
        "aac" => "AAC",
        "flac" => "FLAC",
        "opus" => "Opus",
        "mp3" => "MP3",
        "hdmv_pgs_subtitle" => "PGS",
        "dvd_subtitle" => "DVD",
        "dvb_subtitle" => "DVB",
        "subrip" => "SRT",
        "ass" | "ssa" => "ASS",
        "webvtt" => "VTT",
        "mov_text" => "Text",
        other if other.starts_with("pcm") => "PCM",
        other => other,
    }
}

/// The short labels after a track's language.
fn badges(track: &MediaTrack) -> Vec<String> {
    let mut badges = Vec::new();
    if !track.layout.is_empty() {
        badges.push(track.layout.replace("(side)", ""));
    } else if track.channels > 0 {
        badges.push(format!("{} ch", track.channels));
    }
    badges.push(codec_name(&track.codec).to_owned());
    for (flag, label) in [
        (track_flag::FORCED, "Forced"),
        (track_flag::HEARING_IMPAIRED, "SDH"),
        (track_flag::COMMENTARY, "Commentary"),
        (track_flag::VISUAL_IMPAIRED, "Described"),
        (track_flag::EXTERNAL, "File"),
    ] {
        if track.flags & flag != 0 {
            badges.push(label.into());
        }
    }
    badges
}

pub(super) fn hint(media: &Media, target: Target) -> Option<String> {
    let playback = media.playback()?;
    let Target::Track(hit) = target else {
        return None;
    };
    let text = match hit {
        Hit::Sound(id) | Hit::Subtitle(id) if !usable(playback.track(id)) => {
            "This track cannot be played here".to_owned()
        }
        Hit::Sound(id) => {
            let track = playback.track(id)?;
            format!("Play the {} sound · {}", language_of(track), track.title)
        }
        Hit::Subtitle(NO_TRACK) => "No subtitles".into(),
        Hit::Subtitle(id) => {
            let track = playback.track(id)?;
            format!(
                "Show the {} subtitles · {}",
                language_of(track),
                track.title
            )
        }
        Hit::ForcedOnly => "Show only what the film marks forced: signs and foreign speech".into(),
        Hit::Mix => {
            "Standard keeps the film's range; Night evens it out; Clear dialogue lifts voices"
                .into()
        }
        Hit::Policy => "When subtitles show by themselves in the movies played next".into(),
        Hit::Page(..) => "More tracks".into(),
    };
    Some(text)
}

pub(super) fn draw(c: &mut Canvas, media: &Media, page: [usize; 2], hover: Option<Target>) {
    let Some(playback) = media.playback() else {
        return;
    };
    let Some(choice) = playback.choice() else {
        c.text(
            MARGIN,
            CONTENT_TOP + 60.0,
            26.0,
            "Finding the tracks…",
            MUTED,
        );
        return;
    };
    let hovered = |hit| hover == Some(Target::Track(hit));
    for (column, title, page) in [
        (Column::Sound, "Sound", page[0]),
        (Column::Subtitles, "Subtitles", page[1]),
    ] {
        let x = column_x(column);
        c.text(x, CONTENT_TOP + 28.0, 26.0, title, WHITE);
        let count = pages(playback, column);
        if count > 1 {
            for (step, label) in [(-1i8, "‹"), (1, "›")] {
                let (px, py, pw, ph) = pager_rect(column, step);
                let fill = if hovered(Hit::Page(column, step)) {
                    HOVER
                } else {
                    BUTTON
                };
                c.rounded_rect(px, py, pw, ph, ph / 2.0, fill);
                c.text_centred(px + pw / 2.0, py + 27.0, 28.0, pw, label, WHITE);
            }
            let (px, _, _, _) = pager_rect(column, -1);
            let text = format!("{} of {count}", page.min(count - 1) + 1);
            let width = c.measure(18.0, &text);
            c.text(px - width - 10.0, CONTENT_TOP + 24.0, 18.0, &text, MUTED);
        }
        for (track, rect) in on_page(playback, column, page) {
            let id = track.map_or(NO_TRACK, |t| t.id);
            let (hit, chosen) = match column {
                Column::Sound => (Hit::Sound(id), choice.audio == id),
                Column::Subtitles => (Hit::Subtitle(id), choice.subtitle == id),
            };
            draw_row(c, rect, track, chosen, hovered(hit));
        }
    }
    let (fx, fy, fw, fh) = forced_rect();
    let can_force = choice.subtitle != NO_TRACK;
    let fill = match (hovered(Hit::ForcedOnly) && can_force, choice.forced_only) {
        (true, _) => HOVER,
        (false, true) if can_force => ON,
        _ => BUTTON,
    };
    c.rounded_rect(fx, fy, fw, fh, fh / 2.0, fill);
    let ink = if can_force { WHITE } else { DISABLED_INK };
    c.text_centred(
        fx + fw / 2.0,
        fy + 25.0,
        18.0,
        fw - 16.0,
        "Forced only",
        ink,
    );

    for (hit, rect, label) in [
        (
            Hit::Mix,
            mix_rect(),
            format!("Mix · {}", mix_name(choice.mix)),
        ),
        (
            Hit::Policy,
            policy_rect(),
            format!("Subtitles when · {}", policy_name(media.policy())),
        ),
    ] {
        let (x, y, w, h) = rect;
        let fill = if hovered(hit) { HOVER } else { BUTTON };
        c.rounded_rect(x, y, w, h, h / 2.0, fill);
        c.text_centred(x + w / 2.0, y + 32.0, 22.0, w - 24.0, &label, WHITE);
    }
    if playback.switching.is_some() {
        let x = column_x(Column::Sound) + 110.0;
        c.text(x, CONTENT_TOP + 26.0, 20.0, "Switching…", NOTICE);
    }
}

fn draw_row(c: &mut Canvas, rect: Rect, track: Option<&MediaTrack>, chosen: bool, hover: bool) {
    let (x, y, w, h) = rect;
    let usable = usable(track);
    let fill = match (hover && usable, chosen) {
        (true, _) => HOVER,
        (false, true) => ON,
        (false, false) => [30, 34, 42, 255],
    };
    c.rounded_rect(x, y, w, h, 12.0, fill);
    let ink = if usable { WHITE } else { DISABLED_INK };
    let Some(track) = track else {
        c.text(x + 18.0, y + 31.0, 22.0, "Off", ink);
        return;
    };
    let name = language_of(track);
    let name_w = c.measure(22.0, &name).min(w * 0.45);
    c.text_fit(x + 18.0, y + 31.0, 22.0, w * 0.45, &name, ink);
    let mut details = badges(track).join(" · ");
    if !track.title.is_empty() && !track.title.eq_ignore_ascii_case(&name) {
        details = format!("{} · {details}", track.title);
    }
    let room = w - name_w - 48.0;
    let muted = if usable { MUTED } else { DISABLED_INK };
    c.text_fit(x + name_w + 32.0, y + 30.0, 17.0, room, &details, muted);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::menu::LAYOUT;
    use openloop_protocol::{MediaTracks, TrackKind};

    fn track(id: u32, kind: TrackKind, flags: u16) -> MediaTrack {
        MediaTrack {
            id,
            kind,
            codec: "eac3".into(),
            language: "spa".into(),
            title: "Castilian".into(),
            channels: 6,
            layout: "5.1(side)".into(),
            flags,
        }
    }

    pub(in crate::menu) fn tracks(session: u32, subtitles: u32) -> MediaTracks {
        MediaTracks {
            session,
            audio: vec![
                track(1, TrackKind::Audio, 0),
                track(2, TrackKind::Audio, track_flag::COMMENTARY),
            ],
            subtitles: (0..subtitles)
                .map(|n| {
                    let flags = if n == 1 { track_flag::UNSUPPORTED } else { 0 };
                    track(3 + n, TrackKind::Subtitle, flags)
                })
                .collect(),
            chosen: TrackChoice {
                audio: 1,
                subtitle: 3,
                forced_only: true,
                ..TrackChoice::default()
            },
            note: String::new(),
        }
    }

    #[test]
    fn the_page_fits_above_the_footer() {
        let (x, y, w, h) = policy_rect();
        assert!(x + w <= LAYOUT.0 - MARGIN + 0.5);
        assert!(y + h < super::super::FOOTER_BASELINE - 22.0, "{}", y + h);
    }

    #[test]
    fn badges_say_channels_codec_and_kind() {
        let t = track(
            2,
            TrackKind::Audio,
            track_flag::COMMENTARY | track_flag::EXTERNAL,
        );
        assert_eq!(badges(&t), ["5.1", "DD+", "Commentary", "File"]);
        let unknown = MediaTrack {
            language: "und".into(),
            ..t
        };
        assert_eq!(language_of(&unknown), "Unknown language");
    }

    #[test]
    fn mixes_and_policies_cycle() {
        let mut mix = AudioMix::Standard;
        for _ in 0..3 {
            mix = next_mix(mix);
        }
        assert_eq!(mix, AudioMix::Standard);
        let mut policy = SubtitlePolicy::Foreign;
        for _ in 0..4 {
            policy = next_policy(policy);
        }
        assert_eq!(policy, SubtitlePolicy::Foreign);
    }
}
