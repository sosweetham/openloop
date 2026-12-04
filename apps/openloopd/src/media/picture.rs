//! Pictures of the wearer's media for the headset (docs/ARCHITECTURE.md § Media): a photo itself,
//! a movie's poster or a frame from it, a song's album art, each a JPEG at most the size asked
//! for. They are kept in OpenLoop's own cache, never beside the media, and remade when the file
//! changes.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use openloop_protocol::MediaKind;

use super::places::{self, Allowed, Places, kind_of};
use super::probe::probe;
use super::tools::{Tools, run};

const LIMIT: Duration = Duration::from_secs(30);
/// The cache is trimmed back to [`TRIM_TO`] once it grows past this.
const CACHE_CAP: u64 = 512 << 20;
const TRIM_TO: u64 = 384 << 20;
/// How many pictures are made between looks at the cache's size.
const TRIM_EVERY: u64 = 64;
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
    made: AtomicU64,
}

impl Pictures {
    pub fn new(tools: Tools, cache: PathBuf) -> Pictures {
        Pictures {
            tools,
            cache,
            made: AtomicU64::new(0),
        }
    }

    /// The JPEG for `path`, at most `size` pixels on a side, from the cache when it is there.
    pub fn picture(&self, places: &Places, path: &Allowed, size: u16) -> Result<Vec<u8>, String> {
        let size = size.clamp(32, 4096);
        let kind = kind_of(&path.text()).ok_or("folders have no picture")?;
        let (secs, nanos, bytes) = places::identity(path).map_err(|e| e.to_string())?;
        let key = format!("{}\0{size}\0{secs}.{nanos}\0{bytes}", path.text());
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
        match self.make(places, path, kind, size) {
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
        places: &Places,
        path: &Allowed,
        kind: MediaKind,
        size: u16,
    ) -> Result<Vec<u8>, Problem> {
        match kind {
            MediaKind::Image => self.encode(path, None, size).map_err(Failed),
            MediaKind::Video => {
                if let Some(art) = art_beside(places, path, true) {
                    return self.encode(&art, None, size).map_err(Failed);
                }
                let file = places::open(path, false).map_err(|e| Failed(e.to_string()))?;
                let info = probe(&self.tools, file).map_err(Failed)?;
                let seconds = info.duration_us as f64 / 1e6;
                let at =
                    (seconds * FRAME_AT).min(FRAME_AT_MOST) + info.start_us.max(0) as f64 / 1e6;
                self.encode(path, Some(at), size).map_err(Failed)
            }
            MediaKind::Audio => {
                let file = places::open(path, false).map_err(|e| Failed(e.to_string()))?;
                let info = probe(&self.tools, file).map_err(Failed)?;
                if info.cover.is_some() {
                    return self.encode(path, None, size).map_err(Failed);
                }
                match art_beside(places, path, false) {
                    Some(art) => self.encode(&art, None, size).map_err(Failed),
                    None => Err(Missing("no album art".into())),
                }
            }
            _ => Err(Missing("this has no picture".into())),
        }
    }

    /// The first video stream's frame, at `at` seconds if given, as a JPEG within `size`.
    fn encode(&self, path: &Allowed, at: Option<f64>, size: u16) -> Result<Vec<u8>, String> {
        let file = places::open(path, false).map_err(|e| e.to_string())?;
        let mut command = self.tools.ffmpeg();
        if let Some(at) = at.filter(|&at| at > 0.0) {
            // The keyframe nearest is as good a picture, and much quicker to reach.
            command.args(["-noaccurate_seek", "-ss", &format!("{at:.3}")]);
        }
        let quality = if size <= 512 { "4" } else { "2" };
        command.args([
            "-protocol_whitelist",
            "fd",
            "-i",
            "fd:",
            "-map",
            "0:v:0",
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
        let jpeg = run(command, Some(file), LIMIT)?;
        if jpeg.starts_with(&[0xff, 0xd8]) {
            Ok(jpeg)
        } else {
            Err("ffmpeg made no picture".into())
        }
    }

    /// Writes beside nothing but the cache, through a temporary name, so a reader never sees half
    /// a file.
    fn keep(&self, at: &Path, bytes: &[u8]) {
        let written = fs::create_dir_all(&self.cache).and_then(|()| {
            let temporary = at.with_extension(format!("tmp{}", std::process::id()));
            let mut file = fs::File::create(&temporary)?;
            file.write_all(bytes)?;
            fs::rename(&temporary, at)
        });
        if let Err(e) = written {
            crate::log!("media cache {}: {e}", self.cache.display());
            return;
        }
        if self
            .made
            .fetch_add(1, Ordering::Relaxed)
            .is_multiple_of(TRIM_EVERY)
        {
            trim(&self.cache, CACHE_CAP, TRIM_TO);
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
/// than `cap`.
fn trim(cache: &Path, cap: u64, to: u64) {
    let Ok(entries) = fs::read_dir(cache) else {
        return;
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
        return;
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
        trim(&dir, 1_000, 150);
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            3,
            "under the cap: kept"
        );
        trim(&dir, 250, 150);
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["new"]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
