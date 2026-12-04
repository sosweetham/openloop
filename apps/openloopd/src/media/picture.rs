//! Pictures of the wearer's media for the headset (docs/ARCHITECTURE.md § Media): a photo itself,
//! a movie's poster or a frame from it, a song's album art, each a JPEG at most the size asked
//! for. They are kept in OpenLoop's own cache, never beside the media, and remade when the file
//! changes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use openloop_protocol::{MAX_PICTURE_BYTES, MediaKind};

use super::places::{self, Allowed, Places, kind_of};
use super::probe::probe;
use super::tools::{Tools, run};

const LIMIT: Duration = Duration::from_secs(30);
/// The cache is trimmed back to [`TRIM_TO`] once it grows past this.
const CACHE_CAP: u64 = 512 << 20;
const TRIM_TO: u64 = 384 << 20;
/// The sides a picture may be asked for: `ffmpeg` keeps an even width and height, and larger
/// pictures are not made.
const SMALLEST: u16 = 2;
const LARGEST: u16 = 4096;
/// A movie's frame is taken this far in, or [`FRAME_AT_MOST`] in, whichever is earlier, past
/// the titles and still clear of the plot.
const FRAME_AT: f64 = 0.15;
const FRAME_AT_MOST: f64 = 300.0;
/// Art media players keep beside a movie: `<movie>-poster.jpg` and so on, then the folder's.
const MOVIE_ART: &[&str] = &["-poster", "-thumb", "-landscape", "-fanart", ""];
const FOLDER_ART: &[&str] = &["poster", "folder", "cover", "front", "thumb"];

pub struct Pictures {
    tools: Tools,
    cache: PathBuf,
    /// The cache's size as last counted, plus what was kept since. It starts at the cap, so
    /// the first picture kept counts what is there.
    used: AtomicU64,
    /// Names the temporary files of pictures being kept, which several workers write at once.
    writes: AtomicU64,
}

impl Pictures {
    pub fn new(tools: Tools, cache: PathBuf) -> Pictures {
        Pictures {
            tools,
            cache,
            used: AtomicU64::new(CACHE_CAP),
            writes: AtomicU64::new(0),
        }
    }

    /// The JPEG for `path`, at most `size` pixels on a side, from the cache when it is there.
    pub fn picture(&self, places: &Places, path: &Allowed, size: u16) -> Result<Vec<u8>, String> {
        if size < SMALLEST {
            return Err(format!("a picture is at least {SMALLEST} pixels on a side"));
        }
        let size = size.min(LARGEST);
        let kind = kind_of(&path.text()).ok_or("folders have no picture")?;
        // The art beside a movie or song is part of what the picture is made from, so a poster
        // or cover put there, changed or taken away makes it anew.
        let art = match kind {
            MediaKind::Video => art_beside(places, path, true),
            MediaKind::Audio => art_beside(places, path, false),
            _ => None,
        };
        let mut key = format!("{size}");
        for file in std::iter::once(path).chain(&art) {
            let (secs, nanos, bytes) = places::identity(file).map_err(|e| e.to_string())?;
            key.push_str(&format!("\0{}\0{secs}.{nanos}\0{bytes}", file.text()));
        }
        let cached = self
            .cache
            .join(format!("{:032x}.jpg", fnv128(key.as_bytes())));
        let none = cached.with_extension("none");
        if let Ok(jpeg) = fs::read(&cached) {
            return Ok(jpeg);
        }
        if let Ok(why) = fs::read_to_string(&none) {
            return Err(why);
        }
        match self.make(path, kind, art.as_ref(), size) {
            Ok(jpeg) => {
                self.keep(&cached, &jpeg);
                Ok(jpeg)
            }
            Err(Missing(why)) => {
                self.keep(&none, why.as_bytes());
                Err(why)
            }
            Err(Failed(why)) => Err(why),
        }
    }

    fn make(
        &self,
        path: &Allowed,
        kind: MediaKind,
        art: Option<&Allowed>,
        size: u16,
    ) -> Result<Vec<u8>, Problem> {
        match kind {
            MediaKind::Image => self.encode(path, None, None, size).map_err(Failed),
            MediaKind::Video => {
                if let Some(art) = art {
                    return self.encode(art, None, None, size).map_err(Failed);
                }
                let file = places::open(path, false).map_err(|e| Failed(e.to_string()))?;
                let info = probe(&self.tools, file).map_err(Failed)?;
                let video = info
                    .video
                    .as_ref()
                    .ok_or_else(|| Missing("no picture".into()))?;
                let seconds = info.duration_us as f64 / 1e6;
                let at =
                    (seconds * FRAME_AT).min(FRAME_AT_MOST) + info.start_us.max(0) as f64 / 1e6;
                self.encode(path, Some(video.index), Some(at), size)
                    .map_err(Failed)
            }
            MediaKind::Audio => {
                let file = places::open(path, false).map_err(|e| Failed(e.to_string()))?;
                let info = probe(&self.tools, file).map_err(Failed)?;
                if let Some(cover) = info.cover {
                    return self.encode(path, Some(cover), None, size).map_err(Failed);
                }
                match art {
                    Some(art) => self.encode(art, None, None, size).map_err(Failed),
                    None => Err(Missing("no album art".into())),
                }
            }
            _ => Err(Missing("this has no picture".into())),
        }
    }

    /// Stream `stream`'s frame, or the first video stream's, at `at` seconds if given, as a
    /// JPEG within `size`.
    fn encode(
        &self,
        path: &Allowed,
        stream: Option<usize>,
        at: Option<f64>,
        size: u16,
    ) -> Result<Vec<u8>, String> {
        let file = places::open(path, false).map_err(|e| e.to_string())?;
        let mut command = self.tools.ffmpeg();
        if let Some(at) = at.filter(|&at| at > 0.0) {
            // The keyframe nearest is as good a picture, and much quicker to reach.
            command.args(["-noaccurate_seek", "-ss", &format!("{at:.3}")]);
        }
        let quality = if size <= 512 { "4" } else { "2" };
        let map = stream.map_or_else(|| "0:v:0".to_owned(), |index| format!("0:{index}"));
        command.args([
            "-protocol_whitelist",
            "fd",
            "-i",
            "fd:",
            "-map",
            &map,
            "-frames:v",
            "1",
            "-vf",
            &format!(
                "scale='min({size},iw)':'min({size},ih)':force_original_aspect_ratio=decrease:\
                 force_divisible_by=2,format=yuvj420p"
            ),
            "-c:v",
            "mjpeg",
            "-q:v",
            quality,
            "-f",
            "image2pipe",
            "-",
        ]);
        let jpeg = run(command, Some(file), MAX_PICTURE_BYTES, LIMIT)?;
        if jpeg.starts_with(&[0xff, 0xd8]) {
            Ok(jpeg)
        } else {
            Err("ffmpeg made no picture".into())
        }
    }

    /// Writes beside nothing but the cache, through a temporary file of its own, so a reader
    /// never sees half a file.
    fn keep(&self, at: &Path, bytes: &[u8]) {
        let temporary = at.with_extension(format!(
            "tmp{}-{}",
            std::process::id(),
            self.writes.fetch_add(1, Ordering::Relaxed)
        ));
        let written = fs::create_dir_all(&self.cache).and_then(|()| {
            let mut file = fs::File::options()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(bytes)?;
            fs::rename(&temporary, at)
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&temporary);
            crate::log!("media cache {}: {e}", self.cache.display());
            return;
        }
        let used = self.used.fetch_add(bytes.len() as u64, Ordering::Relaxed) + bytes.len() as u64;
        if used > CACHE_CAP {
            self.used
                .store(trim(&self.cache, CACHE_CAP, TRIM_TO), Ordering::Relaxed);
        }
    }
}

enum Problem {
    /// The file has no picture to make; remembered, so it is not looked for again.
    Missing(String),
    Failed(String),
}
use Problem::{Failed, Missing};

/// Art a media player keeps beside `path`: for a movie `<movie>-poster.jpg` and its kin, then
/// the folder's poster; for a song the folder's cover, or the one picture in a song's folder.
fn art_beside(places: &Places, path: &Allowed, movie: bool) -> Option<Allowed> {
    let dir = places
        .resolve(&path.path.parent()?.to_string_lossy())
        .ok()?;
    let names = places.names_in(&dir).ok()?;
    let lower = |n: &str| n.to_lowercase();
    let stem = path.path.file_stem()?.to_string_lossy().to_lowercase();
    let images: Vec<&String> = names
        .iter()
        .filter(|n| kind_of(n) == Some(MediaKind::Image))
        .collect();
    let named = |stem: &str| {
        images.iter().find(|n| {
            let n = lower(n);
            n.rsplit_once('.').is_some_and(|(s, _)| s == stem)
        })
    };
    let found = if movie {
        MOVIE_ART
            .iter()
            .find_map(|suffix| named(&format!("{stem}{suffix}")))
            .or_else(|| FOLDER_ART.iter().find_map(|art| named(art)))
    } else {
        FOLDER_ART
            .iter()
            .chain(&["albumart", "albumartsmall"])
            .find_map(|art| named(art))
            .or_else(|| named(&stem))
            .or_else(|| {
                let songs = names
                    .iter()
                    .filter(|n| kind_of(n) == Some(MediaKind::Audio))
                    .count();
                (songs == 1 && images.len() == 1).then(|| &images[0])
            })
    }?;
    places
        .resolve(&dir.path.join(found.as_str()).to_string_lossy())
        .ok()
}

/// Removes the oldest pictures until the cache holds at most `to` bytes, once it holds more
/// than `cap`; what it holds then.
fn trim(cache: &Path, cap: u64, to: u64) -> u64 {
    let Ok(entries) = fs::read_dir(cache) else {
        return 0;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file()
                .then_some(())
                .and_then(|()| Some((meta.modified().ok()?, meta.len(), e.path())))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    if total <= cap {
        return total;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= to {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
    total
}

/// FNV-1a over 128 bits: a cache key with no realistic collisions, and the same in every build.
fn fnv128(bytes: &[u8]) -> u128 {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013B;
    bytes.iter().fold(OFFSET, |hash, &b| {
        (hash ^ u128::from(b)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_sized(dir: &Path, name: &str, len: usize) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::write(dir.join(name), vec![0u8; len])
    }

    #[test]
    fn the_cache_key_is_stable_and_spreads() {
        assert_eq!(fnv128(b""), 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d);
        assert_ne!(fnv128(b"a\x00256"), fnv128(b"a\x00512"));
    }

    #[test]
    fn trimming_removes_the_oldest_until_under_the_mark() {
        let dir = std::env::temp_dir().join(format!("openloop-trim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (i, name) in ["old", "mid", "new"].iter().enumerate() {
            write_sized(&dir, name, 100).unwrap();
            let when = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + i as u64);
            fs::File::options()
                .write(true)
                .open(dir.join(name))
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        assert_eq!(trim(&dir, 1_000, 150), 300);
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            3,
            "under the cap: kept"
        );
        assert_eq!(trim(&dir, 250, 150), 100);
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["new"]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
