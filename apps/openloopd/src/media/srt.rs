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

/// `HH:MM:SS,mmm` in microseconds, or `None` for a time that is not one.
fn time(text: &str) -> Option<i64> {
    let text = text.split_whitespace().next()?;
    let (clock, millis) = text.split_once([',', '.'])?;
    let number = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<i64>().ok())?
    };
    let mut parts = clock.split(':');
    let (h, m, s) = (
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    );
    let millis = number(millis.get(..3.min(millis.len()))?)?;
    if parts.next().is_some() || m >= 60 || s >= 60 {
        return None;
    }
    h.checked_mul(3_600_000_000)?
        .checked_add(m * 60_000_000 + s * 1_000_000 + millis * 1_000)
}

/// Text without markup: `<i>`, `<font …>` and the like, and the `{\an8}` style overrides.
/// Any other `<` or `{` is the text's own.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let markup = match c {
            '<' => tag(rest),
            '{' if rest[1..].starts_with('\\') => rest.find('}').map(|end| end + 1),
            _ => None,
        };
        match markup {
            Some(len) => rest = &rest[len..],
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out.replace("\\N", "\n").trim().to_owned()
}

/// The length of the SubRip tag `text` starts with: `<b>`, `</i>`, `<font color="red">`.
fn tag(text: &str) -> Option<usize> {
    const TAGS: &[&str] = &["b", "i", "u", "s", "font"];
    let end = text.find('>')?;
    let inside = text[1..end].strip_prefix('/').unwrap_or(&text[1..end]);
    if inside.contains('<') {
        return None;
    }
    let name = inside
        .split(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default();
    TAGS.iter()
        .any(|t| t.eq_ignore_ascii_case(name))
        .then_some(end + 1)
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

    #[test]
    fn brackets_that_are_not_markup_stay() {
        assert_eq!(
            clean("<font color=\"red\">2 < 3</font> and {Alice} <B>said</b> <3 <i x</i>"),
            "2 < 3 and {Alice} said <3 <i x"
        );
    }

    #[test]
    fn a_time_that_is_not_one_drops_its_cue() {
        assert_eq!(time("01:02:03,456"), Some(3_723_456_000));
        for bad in [
            "99999999999999:00:00,000",
            "-1:00:00,000",
            "00:61:00,000",
            "00:00:+5,000",
            "00:00:00:00,000",
            "00:00,000",
        ] {
            assert_eq!(time(bad), None, "{bad}");
        }
    }
}
