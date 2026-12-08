//! A movie's audio and subtitle tracks as the wearer chooses among them, and which play when
//! nothing is chosen (docs/ARCHITECTURE.md § Media, Tracks).

use openloop_protocol::{
    MediaPrefs, MediaTrack, NO_TRACK, SubtitlePolicy, TrackChoice, TrackKey, TrackKind, language,
    track_flag,
};
use serde_json::Value;

/// Subtitles that are text, which `ffmpeg` converts to SubRip and the headset draws itself.
pub const TEXT_SUBTITLES: &[&str] = &[
    "subrip",
    "srt",
    "ass",
    "ssa",
    "mov_text",
    "webvtt",
    "text",
    "microdvd",
    "sami",
    "mpl2",
    "jacosub",
    "realtext",
    "subviewer",
    "subviewer1",
    "vplayer",
    "pjs",
    "stl",
];
/// Pictures of text the Mac decodes and sends as pictures.
pub const BITMAP_SUBTITLES: &[&str] = &["hdmv_pgs_subtitle", "dvd_subtitle"];
/// Pictures of text not decoded yet.
const UNSUPPORTED_BITMAPS: &[&str] = &["dvb_subtitle", "xsub"];

/// A track of the file, with what choosing it needs beyond what the headset is told.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub track: MediaTrack,
    /// `ffprobe`'s profile: "DTS-HD MA" ranks above plain DTS.
    pub profile: String,
}

/// Reads one `ffprobe` stream as a track; `None` for what is neither sound nor subtitles.
pub fn track(stream: &Value) -> Option<TrackInfo> {
    let kind = match stream["codec_type"].as_str()? {
        "audio" => TrackKind::Audio,
        "subtitle" => TrackKind::Subtitle,
        _ => return None,
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().trim().to_owned();
    let tag = |name: &str| {
        stream["tags"]
            .as_object()
            .and_then(|tags| tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)))
            .map(|(_, v)| text(v))
            .unwrap_or_default()
    };
    let codec = text(&stream["codec_name"]);
    let title = tag("title");
    let disposition = |name: &str| stream["disposition"][name].as_i64() == Some(1);
    let mut flags = title_flags(&title);
    for (name, flag) in [
        ("default", track_flag::DEFAULT),
        ("forced", track_flag::FORCED),
        ("hearing_impaired", track_flag::HEARING_IMPAIRED),
        ("comment", track_flag::COMMENTARY),
        ("original", track_flag::ORIGINAL),
        ("visual_impaired", track_flag::VISUAL_IMPAIRED),
    ] {
        if disposition(name) {
            flags |= flag;
        }
    }
    if kind == TrackKind::Subtitle {
        flags |= codec_flags(&codec);
    }
    let channels = stream["channels"].as_u64().unwrap_or(0).min(255) as u8;
    Some(TrackInfo {
        track: MediaTrack {
            id: u32::try_from(stream["index"].as_u64()?).ok()?,
            kind,
            codec,
            language: tag("language"),
            title,
            channels: if kind == TrackKind::Audio {
                channels
            } else {
                0
            },
            layout: if kind == TrackKind::Audio {
                text(&stream["channel_layout"])
            } else {
                String::new()
            },
            flags,
        },
        profile: text(&stream["profile"]),
    })
}

/// What a subtitle's codec makes it: text, a picture, or one not shown yet.
pub fn codec_flags(codec: &str) -> u16 {
    if BITMAP_SUBTITLES.contains(&codec) {
        track_flag::BITMAP
    } else if UNSUPPORTED_BITMAPS.contains(&codec) {
        track_flag::BITMAP | track_flag::UNSUPPORTED
    } else if TEXT_SUBTITLES.contains(&codec) {
        0
    } else {
        track_flag::UNSUPPORTED
    }
}

/// Flags a title or a file name gives by its whole words: "Forced", "SDH", "Commentary".
pub fn title_flags(title: &str) -> u16 {
    let mut flags = 0;
    for word in title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        flags |= match word.to_ascii_lowercase().as_str() {
            "forced" => track_flag::FORCED,
            "sdh" | "cc" => track_flag::HEARING_IMPAIRED,
            "commentary" => track_flag::COMMENTARY,
            "original" => track_flag::ORIGINAL,
            "description" | "descriptive" => track_flag::VISUAL_IMPAIRED,
            _ => 0,
        };
    }
    flags
}

fn has(track: &MediaTrack, flag: u16) -> bool {
    track.flags & flag != 0
}

/// How much a codec's sound is worth over another's, higher first: lossless first.
fn codec_rank(info: &TrackInfo) -> u8 {
    match info.track.codec.as_str() {
        "truehd" => 7,
        "dts" if info.profile.contains("MA") => 6,
        "flac" => 5,
        codec if codec.starts_with("pcm_") => 5,
        "eac3" => 4,
        "dts" => 3,
        "ac3" => 2,
        "aac" => 1,
        _ => 0,
    }
}

/// A remembered track among `tracks`: by id with the same codec and language, else by codec,
/// language and title.
fn remembered<'a>(tracks: &'a [TrackInfo], key: &TrackKey) -> Option<&'a TrackInfo> {
    let same = |t: &MediaTrack| {
        t.codec == key.codec
            && (t.language == key.language || language::same(&t.language, &key.language))
    };
    tracks
        .iter()
        .find(|t| t.track.id == key.id && same(&t.track))
        .or_else(|| {
            tracks
                .iter()
                .find(|t| same(&t.track) && t.track.title == key.title)
        })
        .filter(|t| !has(&t.track, track_flag::UNSUPPORTED))
}

/// The tracks a movie plays from: what the wearer chose for this file before, else by their
/// languages and subtitle policy.
pub fn choose(audio: &[TrackInfo], subtitles: &[TrackInfo], prefs: &MediaPrefs) -> TrackChoice {
    let memory = prefs.remembered.as_ref();
    let chosen_audio = memory
        .and_then(|m| remembered(audio, &m.audio))
        .or_else(|| best_audio(audio, &prefs.languages));
    let mut choice = TrackChoice {
        audio: chosen_audio.map_or(NO_TRACK, |t| t.track.id),
        mix: prefs.mix,
        ..TrackChoice::default()
    };
    if let Some(memory) = memory {
        if memory.subtitle.id == NO_TRACK {
            return choice;
        }
        if let Some(subtitle) = remembered(subtitles, &memory.subtitle) {
            choice.subtitle = subtitle.track.id;
            choice.forced_only = memory.forced_only && has(&subtitle.track, track_flag::BITMAP);
            return choice;
        }
    }
    let spoken = chosen_audio.map_or("", |t| t.track.language.as_str());
    let understood =
        !language::is_known(spoken) || prefs.languages.iter().any(|l| language::same(l, spoken));
    let subtitle = match prefs.subtitles {
        SubtitlePolicy::Off => None,
        SubtitlePolicy::Always => full_subtitles(subtitles, &prefs.languages),
        SubtitlePolicy::Foreign if !understood => full_subtitles(subtitles, &prefs.languages),
        _ => forced_subtitles(subtitles, spoken),
    }
    .or_else(|| {
        // Only when the sound's language cannot say whether the wearer follows it.
        (!language::is_known(spoken))
            .then(|| marked_subtitles(subtitles, prefs.subtitles))
            .flatten()
    });
    if let Some((id, forced_only)) = subtitle {
        choice.subtitle = id;
        choice.forced_only = forced_only;
    }
    choice
}

/// Sound in the earliest of `languages` the file has, not commentary or description; then the
/// one the file marks default, the original, the better codec, more channels, the first.
fn best_audio<'a>(audio: &'a [TrackInfo], languages: &[String]) -> Option<&'a TrackInfo> {
    let usable: Vec<&TrackInfo> = audio
        .iter()
        .filter(|t| {
            !has(
                &t.track,
                track_flag::COMMENTARY | track_flag::VISUAL_IMPAIRED | track_flag::UNSUPPORTED,
            )
        })
        .collect();
    let rank = |t: &TrackInfo| {
        (
            has(&t.track, track_flag::DEFAULT),
            has(&t.track, track_flag::ORIGINAL),
            codec_rank(t),
            t.track.channels,
            std::cmp::Reverse(t.track.id),
        )
    };
    let in_language = languages.iter().find_map(|wanted| {
        usable
            .iter()
            .filter(|t| language::same(&t.track.language, wanted))
            .max_by_key(|t| rank(t))
    });
    in_language
        .or_else(|| usable.iter().max_by_key(|t| rank(t)))
        .copied()
        .or_else(|| {
            audio
                .iter()
                .find(|t| !has(&t.track, track_flag::UNSUPPORTED))
        })
}

/// Whole subtitles in the first of `languages` there are any in: not forced, for the hearing
/// impaired or commentary where there is a plainer one; then the default, text, the first.
fn full_subtitles(subtitles: &[TrackInfo], languages: &[String]) -> Option<(u32, bool)> {
    let rank = |t: &&TrackInfo| {
        let t = &t.track;
        (
            !has(t, track_flag::FORCED),
            !has(t, track_flag::HEARING_IMPAIRED),
            !has(t, track_flag::COMMENTARY),
            has(t, track_flag::DEFAULT),
            !has(t, track_flag::BITMAP),
            std::cmp::Reverse(t.id),
        )
    };
    languages.iter().find_map(|wanted| {
        subtitles
            .iter()
            .filter(|t| {
                !has(&t.track, track_flag::UNSUPPORTED) && language::same(&t.track.language, wanted)
            })
            .max_by_key(rank)
            .map(|t| (t.track.id, false))
    })
}

/// Only the subtitles the film means everyone to read, in the sound's language: a forced track,
/// else the main picture track shown forced-only, since discs mark forced captions inside it.
fn forced_subtitles(subtitles: &[TrackInfo], spoken: &str) -> Option<(u32, bool)> {
    let usable = || {
        subtitles.iter().filter(|t| {
            !has(&t.track, track_flag::UNSUPPORTED) && language::same(&t.track.language, spoken)
        })
    };
    if let Some(forced) = usable().find(|t| has(&t.track, track_flag::FORCED)) {
        return Some((forced.track.id, false));
    }
    usable()
        .filter(|t| {
            has(&t.track, track_flag::BITMAP)
                && !has(
                    &t.track,
                    track_flag::HEARING_IMPAIRED | track_flag::COMMENTARY,
                )
        })
        .min_by_key(|t| (!has(&t.track, track_flag::DEFAULT), t.track.id))
        .map(|t| (t.track.id, true))
}

/// What the file asks to show, as players do: its default or forced track, or only a forced one
/// when the wearer wants no more.
fn marked_subtitles(subtitles: &[TrackInfo], policy: SubtitlePolicy) -> Option<(u32, bool)> {
    let marks = match policy {
        SubtitlePolicy::Off => return None,
        SubtitlePolicy::ForcedOnly => track_flag::FORCED,
        _ => track_flag::DEFAULT | track_flag::FORCED,
    };
    subtitles
        .iter()
        .find(|t| has(&t.track, marks) && !has(&t.track, track_flag::UNSUPPORTED))
        .map(|t| (t.track.id, false))
}

/// What the headset keeps of a choice, to find the same tracks next time.
#[cfg(test)]
fn memory(
    audio: &[TrackInfo],
    subtitles: &[TrackInfo],
    choice: &TrackChoice,
) -> openloop_protocol::TrackMemory {
    let key = |tracks: &[TrackInfo], id: u32| {
        tracks.iter().find(|t| t.track.id == id).map_or(
            TrackKey {
                id: NO_TRACK,
                ..TrackKey::default()
            },
            |t| TrackKey {
                id,
                codec: t.track.codec.clone(),
                language: t.track.language.clone(),
                title: t.track.title.clone(),
            },
        )
    };
    openloop_protocol::TrackMemory {
        audio: key(audio, choice.audio),
        subtitle: key(subtitles, choice.subtitle),
        forced_only: choice.forced_only,
    }
}

/// `wanted` as it can be played: an id not listed, or listed and not playable, keeps the
/// track of `current`, with the reason for the wearer.
pub fn validate(
    audio: &[TrackInfo],
    subtitles: &[TrackInfo],
    current: &TrackChoice,
    wanted: &TrackChoice,
) -> (TrackChoice, String) {
    let mut choice = *wanted;
    let mut notes = Vec::new();
    let find = |tracks: &[TrackInfo], id: u32| tracks.iter().find(|t| t.track.id == id).cloned();
    match find(audio, wanted.audio) {
        Some(t) if !has(&t.track, track_flag::UNSUPPORTED) => {}
        Some(_) => {
            notes.push("That sound cannot be played".to_owned());
            choice.audio = current.audio;
        }
        None => {
            notes.push("That sound is not in the movie".to_owned());
            choice.audio = current.audio;
        }
    }
    if wanted.subtitle != NO_TRACK {
        match find(subtitles, wanted.subtitle) {
            Some(t) if !has(&t.track, track_flag::UNSUPPORTED) => {
                choice.forced_only &= has(&t.track, track_flag::BITMAP);
            }
            Some(t) => {
                notes.push(if t.track.codec == "dvb_subtitle" {
                    "DVB subtitles cannot be shown yet".to_owned()
                } else {
                    format!("{} subtitles cannot be shown", t.track.codec)
                });
                choice.subtitle = current.subtitle;
                choice.forced_only = current.forced_only;
            }
            None => {
                notes.push("Those subtitles are not in the movie".to_owned());
                choice.subtitle = current.subtitle;
                choice.forced_only = current.forced_only;
            }
        }
    } else {
        choice.forced_only = false;
    }
    (choice, notes.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::{AudioMix, TrackKind};

    fn audio(id: u32, codec: &str, language: &str, channels: u8, flags: u16) -> TrackInfo {
        TrackInfo {
            track: MediaTrack {
                id,
                kind: TrackKind::Audio,
                codec: codec.into(),
                language: language.into(),
                title: String::new(),
                channels,
                layout: String::new(),
                flags,
            },
            profile: String::new(),
        }
    }

    fn subtitle(id: u32, codec: &str, language: &str, title: &str, flags: u16) -> TrackInfo {
        TrackInfo {
            track: MediaTrack {
                id,
                kind: TrackKind::Subtitle,
                codec: codec.into(),
                language: language.into(),
                title: title.into(),
                flags: flags | title_flags(title) | codec_flags(codec),
                ..MediaTrack::default()
            },
            profile: String::new(),
        }
    }

    fn prefs(languages: &[&str], subtitles: SubtitlePolicy) -> MediaPrefs {
        MediaPrefs {
            languages: languages.iter().map(|l| (*l).to_owned()).collect(),
            subtitles,
            ..MediaPrefs::default()
        }
    }

    fn film() -> (Vec<TrackInfo>, Vec<TrackInfo>) {
        let mut truehd = audio(1, "truehd", "eng", 8, 0);
        truehd.track.title = "English TrueHD Atmos 7.1 - Original".into();
        truehd.track.flags |= title_flags(&truehd.track.title);
        (
            vec![
                truehd,
                audio(2, "ac3", "eng", 6, 0),
                audio(3, "eac3", "eng", 6, 0),
            ],
            vec![
                subtitle(4, "hdmv_pgs_subtitle", "eng", "English", 0),
                subtitle(5, "hdmv_pgs_subtitle", "eng", "English (SDH)", 0),
                subtitle(6, "hdmv_pgs_subtitle", "fre", "French", 0),
                subtitle(7, "hdmv_pgs_subtitle", "eng", "English (Commentary)", 0),
            ],
        )
    }

    #[test]
    fn the_film_plays_truehd_and_the_english_pictures_forced_only() {
        let (a, s) = film();
        let choice = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Foreign));
        assert_eq!(
            choice,
            TrackChoice {
                audio: 1,
                subtitle: 4,
                forced_only: true,
                mix: AudioMix::Standard
            }
        );
        let off = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Off));
        assert_eq!((off.subtitle, off.forced_only), (NO_TRACK, false));
        let always = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Always));
        assert_eq!((always.subtitle, always.forced_only), (4, false));
        let french = choose(&a, &s, &prefs(&["fra"], SubtitlePolicy::Foreign));
        assert_eq!(
            (french.audio, french.subtitle, french.forced_only),
            (1, 6, false),
            "English sound for a French speaker: French subtitles"
        );
    }

    /// `ffprobe -show_streams -show_format` of the UHD film this was made for, stream metadata
    /// only.
    const SPIDER_VERSE: &str = include_str!("testdata/spider-verse-streams.json");

    #[test]
    fn the_uhd_film_lists_its_tracks_and_takes_truehd_and_english_forced_only() {
        let probe = crate::media::probe::parse(SPIDER_VERSE).unwrap();
        let (a, s) = (probe.audio_tracks(), probe.subtitle_tracks());
        assert_eq!((a.len(), s.len()), (3, 52));
        assert!(s.iter().all(|t| t.track.flags & track_flag::BITMAP != 0));
        let titled = |title: &str| s.iter().find(|t| t.track.title == title).unwrap();
        assert_ne!(
            titled("English (SDH)").track.flags & track_flag::HEARING_IMPAIRED,
            0
        );
        assert_ne!(
            titled("English (Commentary)").track.flags & track_flag::COMMENTARY,
            0
        );
        assert_eq!(titled("English").track.flags, track_flag::BITMAP);
        assert_ne!(a[0].track.flags & track_flag::ORIGINAL, 0, "{:?}", a[0]);
        assert_eq!(
            (a[0].track.channels, a[0].track.layout.as_str()),
            (8, "7.1")
        );
        let choice = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Foreign));
        assert_eq!(
            (choice.audio, choice.subtitle, choice.forced_only),
            (1, 4, true)
        );
        let german = choose(&a, &s, &prefs(&["ger"], SubtitlePolicy::Foreign));
        assert_eq!(
            (german.audio, german.subtitle, german.forced_only),
            (1, 19, false)
        );
    }

    #[test]
    fn sound_in_no_known_language_shows_what_the_file_marks() {
        let a = vec![audio(1, "aac", "", 2, 0)];
        let s = vec![
            subtitle(2, "subrip", "", "", 0),
            subtitle(3, "subrip", "", "", track_flag::DEFAULT),
        ];
        let choice = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Foreign));
        assert_eq!(choice.subtitle, 3);
        let none = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::ForcedOnly));
        assert_eq!(none.subtitle, NO_TRACK);
    }

    #[test]
    fn foreign_sound_takes_plain_subtitles_in_the_wearers_language() {
        let a = vec![audio(1, "aac", "spa", 2, track_flag::DEFAULT)];
        let s = vec![
            subtitle(2, "subrip", "eng", "English (SDH)", 0),
            subtitle(3, "subrip", "eng", "English Forced", 0),
            subtitle(4, "subrip", "eng", "English", 0),
            subtitle(5, "subrip", "spa", "Español", 0),
        ];
        let choice = choose(&a, &s, &prefs(&["eng"], SubtitlePolicy::Foreign));
        assert_eq!((choice.audio, choice.subtitle), (1, 4));
        let native = choose(&a, &s, &prefs(&["spa"], SubtitlePolicy::ForcedOnly));
        assert_eq!(
            native.subtitle, NO_TRACK,
            "no forced Spanish track, no pictures"
        );
    }

    #[test]
    fn without_a_language_match_the_default_then_the_better_codec_wins() {
        let a = vec![
            audio(1, "ac3", "jpn", 6, 0),
            audio(2, "aac", "jpn", 2, track_flag::DEFAULT),
            audio(3, "truehd", "jpn", 8, track_flag::COMMENTARY),
        ];
        assert_eq!(
            choose(&a, &[], &prefs(&["eng"], SubtitlePolicy::Off)).audio,
            2
        );
        let a = vec![
            audio(1, "ac3", "ger", 6, 0),
            audio(2, "eac3", "deu", 6, 0),
            audio(3, "aac", "eng", 2, 0),
        ];
        assert_eq!(
            choose(&a, &[], &prefs(&["de"], SubtitlePolicy::Off)).audio,
            2,
            "B and T forms are one language, and E-AC-3 ranks over AC-3"
        );
        let mut ma = audio(4, "dts", "ger", 8, 0);
        ma.profile = "DTS-HD MA".into();
        let a = vec![audio(1, "dts", "ger", 8, 0), ma];
        assert_eq!(
            choose(&a, &[], &prefs(&["ger"], SubtitlePolicy::Off)).audio,
            4
        );
    }

    #[test]
    fn a_remembered_choice_is_found_again_by_its_language_and_title() {
        let (a, s) = film();
        let mut memory = memory(
            &a,
            &s,
            &TrackChoice {
                audio: 3,
                subtitle: 5,
                forced_only: false,
                mix: AudioMix::Night,
            },
        );
        memory.subtitle.id = 99;
        let p = MediaPrefs {
            remembered: Some(memory.clone()),
            ..prefs(&["eng"], SubtitlePolicy::Foreign)
        };
        let choice = choose(&a, &s, &p);
        assert_eq!((choice.audio, choice.subtitle), (3, 5));
        memory.audio.id = 2;
        memory.audio.codec = "dts".into();
        let p = MediaPrefs {
            remembered: Some(memory.clone()),
            ..p
        };
        assert_eq!(choose(&a, &s, &p).audio, 1, "a codec changed is no match");
        memory.subtitle = TrackKey {
            id: NO_TRACK,
            ..TrackKey::default()
        };
        let p = MediaPrefs {
            remembered: Some(memory),
            ..p
        };
        assert_eq!(choose(&a, &s, &p).subtitle, NO_TRACK, "remembered off");
    }

    #[test]
    fn titles_and_codecs_give_their_flags() {
        assert_eq!(title_flags("English (SDH)"), track_flag::HEARING_IMPAIRED);
        assert_eq!(title_flags("Director's Commentary"), track_flag::COMMENTARY);
        assert_eq!(title_flags("Forcedly"), 0, "whole words only");
        assert_eq!(
            codec_flags("dvb_subtitle"),
            track_flag::BITMAP | track_flag::UNSUPPORTED
        );
        assert_eq!(codec_flags("ass"), 0);
        assert_eq!(codec_flags("eia_608"), track_flag::UNSUPPORTED);
    }

    #[test]
    fn an_unplayable_choice_keeps_the_current_track_and_says_why() {
        let (a, mut s) = film();
        s.push(subtitle(8, "dvb_subtitle", "eng", "", 0));
        let current = TrackChoice {
            audio: 1,
            subtitle: 4,
            forced_only: true,
            mix: AudioMix::Standard,
        };
        let (choice, note) = validate(
            &a,
            &s,
            &current,
            &TrackChoice {
                audio: 3,
                subtitle: 8,
                ..current
            },
        );
        assert_eq!((choice.audio, choice.subtitle), (3, 4));
        assert_eq!(note, "DVB subtitles cannot be shown yet");
        let (choice, note) = validate(
            &a,
            &s,
            &current,
            &TrackChoice {
                audio: 77,
                subtitle: NO_TRACK,
                ..current
            },
        );
        assert_eq!(
            (choice.audio, choice.subtitle, choice.forced_only),
            (1, NO_TRACK, false)
        );
        assert!(!note.is_empty());
    }
}
