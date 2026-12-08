//! Subtitle files beside a movie: `<movie>.srt`, `<movie>.en.forced.srt`, the files of a `Subs`
//! or `Subtitles` folder next to it, as text (SubRip, ASS/SSA, WebVTT) or pictures (`.sup`,
//! `.idx` with its `.sub`). Listed as tracks the wearer chooses from, and read whole when chosen
//! (docs/ARCHITECTURE.md § Media, Subtitles).

use std::io::Read;
use std::time::Duration;

use openloop_protocol::{EXTERNAL_TRACK_BASE, MediaTrack, TrackKind, language, track_flag};

use super::pgs::{self, Picture};
use super::places::{self, Allowed, Places, natural};
use super::srt::{self, Cue};
use super::tools::{self, Tools};
use super::tracks;
use super::vobsub;

/// The longest subtitle file read; a `.sub` of pictures may be larger than text.
const MAX_TEXT: u64 = 4 << 20;
const MAX_PICTURES: u64 = 64 << 20;
const FOLDERS: &[&str] = &["Subs", "Subtitles", "subs", "subtitles"];
const CONVERT_WITHIN: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    SubRip,
    /// ASS, SSA or WebVTT, which `ffmpeg` turns into SubRip.
    Convert,
    Sup,
    /// `.idx` with its `.sub`.
    VobSub,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sidecar {
    pub track: MediaTrack,
    pub path: Allowed,
    pub format: Format,
}

/// What a subtitle file holds, read.
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Text(Vec<Cue>),
    Pictures(Vec<Picture>),
}

fn format_of(name: &str) -> Option<(Format, &'static str)> {
    let (_, extension) = name.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "srt" => (Format::SubRip, "subrip"),
        "ass" => (Format::Convert, "ass"),
        "ssa" => (Format::Convert, "ssa"),
        "vtt" => (Format::Convert, "webvtt"),
        "sup" => (Format::Sup, "hdmv_pgs_subtitle"),
        "idx" => (Format::VobSub, "dvd_subtitle"),
        _ => return None,
    })
}

/// The subtitle files beside `movie`, in the order the folders list them.
pub fn find(places: &Places, movie: &Allowed) -> Vec<Sidecar> {
    let Some(dir) = movie
        .path
        .parent()
        .and_then(|p| places.resolve(&p.to_string_lossy()).ok())
    else {
        return Vec::new();
    };
    let stem = movie
        .path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().to_lowercase());
    let mut found: Vec<(Allowed, String)> = Vec::new();
    let names = places.names_in(&dir).unwrap_or_default();
    for name in &names {
        let lower = name.to_lowercase();
        if format_of(name).is_some()
            && lower.starts_with(&stem)
            && let Ok(path) = places.resolve(&dir.path.join(name).to_string_lossy())
        {
            found.push((path, name.get(stem.len()..).unwrap_or_default().to_owned()));
        }
    }
    for folder in FOLDERS {
        if !names.iter().any(|n| n == folder) {
            continue;
        }
        let Ok(sub) = places.resolve(&dir.path.join(folder).to_string_lossy()) else {
            continue;
        };
        for name in places.names_in(&sub).unwrap_or_default() {
            if format_of(&name).is_some()
                && let Ok(path) = places.resolve(&sub.path.join(&name).to_string_lossy())
            {
                let rest = match name.to_lowercase().starts_with(&stem) {
                    true => name.get(stem.len()..).unwrap_or_default().to_owned(),
                    false => name.clone(),
                };
                found.push((path, rest));
            }
        }
    }
    found.sort_by(|a, b| natural(&a.0.text(), &b.0.text()));
    found.dedup_by(|a, b| a.0 == b.0);
    found
        .into_iter()
        .filter_map(|(path, rest)| {
            let name = path.path.file_name()?.to_string_lossy().into_owned();
            let (format, codec) = format_of(&name)?;
            let (language, flags) = described(&rest);
            Some((path, name, format, codec, language, flags))
        })
        .enumerate()
        .map(
            |(n, (path, name, format, codec, language, flags))| Sidecar {
                track: MediaTrack {
                    id: EXTERNAL_TRACK_BASE + n as u32,
                    kind: TrackKind::Subtitle,
                    codec: codec.to_owned(),
                    language,
                    title: name,
                    flags: flags | track_flag::EXTERNAL | tracks::codec_flags(codec),
                    ..MediaTrack::default()
                },
                path,
                format,
            },
        )
        .collect()
}

/// The language and flags the parts of a name after the movie's give: `.en.forced.srt`,
/// `_English_SDH.srt`.
fn described(rest: &str) -> (String, u16) {
    let without_extension = rest.rsplit_once('.').map_or(rest, |(stem, _)| stem);
    let mut language = String::new();
    for word in without_extension
        .split(['.', '_', '-', ' ', '(', ')', '[', ']'])
        .filter(|w| !w.is_empty())
    {
        if language.is_empty()
            && let Some(code) = language::from_word(word)
        {
            language = code.to_owned();
        }
    }
    (language, tracks::title_flags(without_extension))
}

/// Reads a subtitle file whole: SubRip as it is, the other text formats through `ffmpeg`,
/// pictures with the Mac's own decoders.
pub fn load(tools: &Tools, places: &Places, sidecar: &Sidecar) -> Result<Loaded, String> {
    let read = |path: &Allowed, most: u64| -> Result<Vec<u8>, String> {
        let fd = places::open(path, false).map_err(|e| format!("{}: {e}", path.text()))?;
        let mut bytes = Vec::new();
        std::fs::File::from(fd)
            .take(most)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{}: {e}", path.text()))?;
        Ok(bytes)
    };
    match sidecar.format {
        Format::SubRip => Ok(Loaded::Text(srt::parse(&String::from_utf8_lossy(&read(
            &sidecar.path,
            MAX_TEXT,
        )?)))),
        Format::Convert => {
            let fd = places::open(&sidecar.path, false).map_err(|e| e.to_string())?;
            let mut command = tools.ffmpeg();
            command.args([
                "-protocol_whitelist",
                "fd",
                "-i",
                "fd:",
                "-map",
                "0:s:0",
                "-c:s",
                "srt",
                "-f",
                "srt",
                "-",
            ]);
            let text = tools::run(command, Some(fd), MAX_TEXT as usize, CONVERT_WITHIN)?;
            Ok(Loaded::Text(srt::parse(&String::from_utf8_lossy(&text))))
        }
        Format::Sup => Ok(Loaded::Pictures(pgs::read_sup(&read(
            &sidecar.path,
            MAX_PICTURES,
        )?))),
        Format::VobSub => {
            let idx = String::from_utf8_lossy(&read(&sidecar.path, MAX_TEXT)?).into_owned();
            let sub_path = sidecar.path.path.with_extension("sub");
            let sub = places.resolve(&sub_path.to_string_lossy()).or_else(|_| {
                places.resolve(&sidecar.path.path.with_extension("SUB").to_string_lossy())
            })?;
            Ok(Loaded::Pictures(vobsub::read_pair(
                &idx,
                &read(&sub, MAX_PICTURES)?,
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_names_parts_give_its_language_and_flags() {
        assert_eq!(
            described(".en.forced.srt"),
            ("eng".into(), track_flag::FORCED)
        );
        assert_eq!(
            described("_English_SDH.srt"),
            ("eng".into(), track_flag::HEARING_IMPAIRED)
        );
        assert_eq!(described(".fra.srt").0, "fre");
        assert_eq!(described(".srt"), (String::new(), 0));
        assert_eq!(described("2_Spanish.srt").0, "spa");
    }

    #[test]
    fn files_beside_and_in_a_subs_folder_are_listed_in_order() {
        let dir = std::env::temp_dir().join(format!("openloopd-sidecar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Film/Subs")).unwrap();
        for name in [
            "Film/Movie.mkv",
            "Film/Movie.srt",
            "Film/Movie.fr.forced.srt",
            "Film/Movie.sup",
            "Film/Movie.idx",
            "Film/Movie.sub",
            "Film/Other.srt",
            "Film/notes.txt",
            "Film/Subs/2_English.srt",
            "Film/Subs/10_German.ass",
        ] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let places = Places::new(dir.clone(), Vec::new()).unwrap();
        let movie = places
            .resolve(&dir.join("Film/Movie.mkv").to_string_lossy())
            .unwrap();
        let found = find(&places, &movie);
        let names: Vec<(&str, &str, u32)> = found
            .iter()
            .map(|s| {
                (
                    s.track.title.as_str(),
                    s.track.language.as_str(),
                    s.track.id - EXTERNAL_TRACK_BASE,
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("Movie.fr.forced.srt", "fre", 0),
                ("Movie.idx", "", 1),
                ("Movie.srt", "", 2),
                ("Movie.sup", "", 3),
                ("2_English.srt", "eng", 4),
                ("10_German.ass", "ger", 5),
            ]
        );
        assert!(
            found
                .iter()
                .all(|s| s.track.flags & track_flag::EXTERNAL != 0)
        );
        assert_eq!(found[1].format, Format::VobSub);
        assert!(found[1].track.flags & track_flag::BITMAP != 0);
        assert!(found[0].track.flags & track_flag::FORCED != 0);
        std::fs::write(
            dir.join("Film/Movie.srt"),
            "1\n00:00:01,000 --> 00:00:02,000\nHi\n",
        )
        .unwrap();
        let tools = Tools {
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            encoder: None,
        };
        let Ok(Loaded::Text(cues)) = load(&tools, &places, &found[2]) else {
            panic!("the SubRip file reads");
        };
        assert_eq!(cues[0].text, "Hi");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
