//! Subtitles from a SubRip file beside a movie, `<movie>.srt` or `<movie>.<language>.srt`, for a
//! movie with none of its own.

use std::io::Read;

use super::places::{self, Allowed, Places, natural};

/// The longest subtitle file read.
const MAX_BYTES: u64 = 4 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

/// The cues of the SubRip file beside `movie`, in time order; empty when there is none.
pub fn beside(places: &Places, movie: &Allowed) -> Vec<Cue> {
    let Some(file) = sidecar(places, movie) else {
        return Vec::new();
    };
    let Ok(fd) = places::open(&file, false) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if std::fs::File::from(fd)
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return Vec::new();
    }
    parse(&String::from_utf8_lossy(&bytes))
}

fn sidecar(places: &Places, movie: &Allowed) -> Option<Allowed> {
    let dir = places
        .resolve(&movie.path.parent()?.to_string_lossy())
        .ok()?;
    let stem = movie.path.file_stem()?.to_string_lossy().to_lowercase();
    let mut names: Vec<String> = places
        .names_in(&dir)
        .ok()?
        .into_iter()
        .filter(|n| {
            let n = n.to_lowercase();
            n.strip_suffix(".srt").is_some_and(|s| {
                s == stem
                    || s.strip_prefix(&stem)
                        .is_some_and(|rest| rest.starts_with('.'))
            })
        })
        .collect();
    names.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| natural(a, b)));
    let name = names.first()?;
    places.resolve(&dir.path.join(name).to_string_lossy()).ok()
}

/// SubRip: numbered blocks of a time line and text, separated by blank lines.
pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let mut lines = block
            .lines()
            .map(str::trim_end)
            .skip_while(|l| l.is_empty());
        let Some(mut first) = lines.next() else {
            continue;
        };
        if !first.contains("-->") {
            let Some(next) = lines.next() else {
                continue;
            };
            first = next;
        }
        let Some((start, end)) = first.split_once("-->") else {
            continue;
        };
        let (Some(start_us), Some(end_us)) = (time(start), time(end)) else {
            continue;
        };
        let text = clean(&lines.collect::<Vec<_>>().join("\n"));
        if !text.is_empty() {
            cues.push(Cue {
                start_us,
                end_us,
                text,
            });
        }
    }
    cues.sort_by_key(|c| c.start_us);
    cues
}

/// `HH:MM:SS,mmm` in microseconds.
fn time(text: &str) -> Option<i64> {
    let text = text.split_whitespace().next()?;
    let (clock, millis) = text.split_once([',', '.'])?;
    let mut parts = clock.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
    let millis: i64 = millis.get(..3.min(millis.len()))?.parse().ok()?;
    Some(((h * 60 + m) * 60 + s) * 1_000_000 + millis * 1_000)
}

/// Text without markup: `<i>`, `<font …>` and the `{\an8}` style overrides.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = (0, 0);
    for c in text.chars() {
        match c {
            '<' => depth.0 += 1,
            '>' if depth.0 > 0 => depth.0 -= 1,
            '{' => depth.1 += 1,
            '}' if depth.1 > 0 => depth.1 -= 1,
            _ if depth == (0, 0) => out.push(c),
            _ => {}
        }
    }
    out.replace("\\N", "\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_become_cues_without_their_markup() {
        let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:03,500\r\nHello <i>there</i>\r\n\r\n\
                   2\n00:01:02.250 --> 00:01:04,000 X1:0\n{\\an8}Two\nlines\n\n3\nbroken\n\n";
        assert_eq!(
            parse(srt),
            [
                Cue {
                    start_us: 1_000_000,
                    end_us: 3_500_000,
                    text: "Hello there".into()
                },
                Cue {
                    start_us: 62_250_000,
                    end_us: 64_000_000,
                    text: "Two\nlines".into()
                },
            ]
        );
    }

    #[test]
    fn an_ass_line_loses_its_overrides() {
        assert_eq!(clean("{\\i1}Hi{\\i0}\\Nthere"), "Hi\nthere");
    }
}
