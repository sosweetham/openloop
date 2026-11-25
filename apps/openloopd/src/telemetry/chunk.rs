//! The telemetry cache on disk (docs/ARCHITECTURE.md § Telemetry): chunk files of sampled rows,
//! the oldest deleted first to keep the folder under its cap.
//!
//! A chunk is `<start unix ms>.olt.gz`: gzip members one after another, as `gzip -c a >> f`
//! makes, so `gunzip -c` reads it whole and a member cut short by a crash loses only itself.
//! Decompressed, a chunk is little-endian records:
//! - first `OLT1`, then the catalog: `u8` track count, and per track its id and its series ids,
//!   each a `u16` length and UTF-8, the ids after a `u16` count;
//! - then rows: `u8` track index into that catalog, `u64` sequence, `u64` Unix ms, and one
//!   `f32` per series of the track, NaN for none.
//!
//! A reader maps series by id, so chunks from builds with other catalogs still read.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;

use super::catalog::Track;
use super::live::Row;

const MAGIC: &[u8; 4] = b"OLT1";
const EXTENSION: &str = ".olt.gz";
/// A chunk is closed after this long, so the oldest data goes in steps of this size.
const CHUNK_SPAN_MS: u64 = 10 * 60 * 1000;
const CHUNK_MAX_BYTES: u64 = 4 << 20;
const CHUNK_MIN_BYTES: u64 = 64 << 10;

/// One chunk file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub path: PathBuf,
    /// Unix ms of its first row, from its name.
    pub start_ms: u64,
    pub bytes: u64,
    /// Unix ms it was last written, which is about its newest row's time.
    pub modified_ms: u64,
}

struct Current {
    path: PathBuf,
    start_ms: u64,
    bytes: u64,
}

pub struct Disk {
    dir: PathBuf,
    cap_bytes: u64,
    current: Option<Current>,
    /// Rows up to this sequence number were cleared before they reached the disk.
    cleared_through: u64,
    newest_ms: Option<u64>,
}

impl Disk {
    /// The cache at `dir`, trimmed to `cap_mb` at once.
    pub fn open(dir: PathBuf, cap_mb: u32) -> Disk {
        let mut disk = Disk {
            dir,
            cap_bytes: 0,
            current: None,
            cleared_through: 0,
            newest_ms: None,
        };
        disk.set_cap(cap_mb);
        disk
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn cap_mb(&self) -> u32 {
        (self.cap_bytes >> 20) as u32
    }

    /// Takes effect at once: the oldest chunks go until the rest fit, and a cap of 0 deletes
    /// every chunk.
    pub fn set_cap(&mut self, cap_mb: u32) {
        self.cap_bytes = u64::from(cap_mb) << 20;
        let _ = self.evict();
    }

    fn chunk_limit(&self) -> u64 {
        (self.cap_bytes / 8).clamp(CHUNK_MIN_BYTES, CHUNK_MAX_BYTES)
    }

    /// Every chunk, oldest first.
    pub fn chunks(&self) -> Vec<Chunk> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut chunks: Vec<Chunk> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name();
                let start_ms = start_of(name.to_str()?)?;
                let meta = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                Some(Chunk {
                    path: entry.path(),
                    start_ms,
                    bytes: meta.len(),
                    modified_ms: meta
                        .modified()
                        .ok()
                        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_millis() as u64),
                })
            })
            .collect();
        chunks.sort_by(|a, b| (a.start_ms, &a.path).cmp(&(b.start_ms, &b.path)));
        chunks
    }

    /// Deletes the oldest chunks until the rest fit under the cap.
    fn evict(&mut self) -> io::Result<()> {
        let chunks = self.chunks();
        let mut total: u64 = chunks.iter().map(|c| c.bytes).sum();
        for chunk in chunks {
            if total <= self.cap_bytes {
                break;
            }
            if self.current.as_ref().is_some_and(|c| c.path == chunk.path) {
                self.current = None;
            }
            fs::remove_file(&chunk.path)?;
            total -= chunk.bytes;
        }
        Ok(())
    }

    /// Appends `rows` as one gzip member, starting a chunk when the current one is full or old,
    /// then trims the cache to its cap. Nothing is written under a cap of 0.
    pub fn write(&mut self, rows: &[Row]) -> io::Result<()> {
        let rows: Vec<&Row> = rows
            .iter()
            .filter(|r| r.seq > self.cleared_through)
            .collect();
        let Some(first) = rows.first() else {
            return Ok(());
        };
        if self.cap_bytes == 0 {
            return Ok(());
        }
        let limit = self.chunk_limit();
        if self.current.as_ref().is_some_and(|c| {
            c.bytes >= limit || first.t_ms.saturating_sub(c.start_ms) >= CHUNK_SPAN_MS
        }) {
            self.current = None;
        }
        let mut raw = Vec::with_capacity(rows.len() * 128);
        if self.current.is_none() {
            fs::create_dir_all(&self.dir)?;
            let path = self.free_name(first.t_ms);
            raw.extend_from_slice(MAGIC);
            encode_catalog(&mut raw);
            self.current = Some(Current {
                path,
                start_ms: first.t_ms,
                bytes: 0,
            });
        }
        for row in &rows {
            encode_row(row, &mut raw);
        }
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&raw)?;
        let member = gz.finish()?;
        let current = self.current.as_mut().expect("a chunk was opened above");
        let written = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current.path)
            .and_then(|mut file| file.write_all(&member));
        if let Err(e) = written {
            // A member cut short would hide every later one from a reader.
            self.current = None;
            return Err(e);
        }
        current.bytes += member.len() as u64;
        self.newest_ms = rows.iter().map(|r| r.t_ms).max().max(self.newest_ms);
        self.evict()
    }

    fn free_name(&self, start_ms: u64) -> PathBuf {
        let mut path = self.dir.join(format!("{start_ms}{EXTENSION}"));
        let mut n = 1;
        while path.exists() {
            path = self.dir.join(format!("{start_ms}-{n}{EXTENSION}"));
            n += 1;
        }
        path
    }

    /// Deletes every chunk; rows up to `through_seq` that are still on their way are dropped.
    pub fn clear(&mut self, through_seq: u64) -> io::Result<()> {
        self.cleared_through = self.cleared_through.max(through_seq);
        self.current = None;
        self.newest_ms = None;
        for chunk in self.chunks() {
            fs::remove_file(&chunk.path)?;
        }
        Ok(())
    }

    /// Unix ms of the newest row on disk.
    pub fn newest_ms(&self, chunks: &[Chunk]) -> Option<u64> {
        let modified = chunks.iter().map(|c| c.modified_ms).max();
        modified.max(self.newest_ms).filter(|_| !chunks.is_empty())
    }

    /// Calls `f` with every row from `from_ms` to `to_ms` in the chunks, oldest first, mapped to
    /// this build's catalog. A chunk that cannot be read, or the rest of one cut short, is
    /// skipped.
    pub fn for_each_row(
        &self,
        from_ms: u64,
        to_ms: u64,
        mut f: impl FnMut(Row) -> io::Result<()>,
    ) -> io::Result<()> {
        let chunks = self.chunks();
        for (i, chunk) in chunks.iter().enumerate() {
            let ends = chunks
                .get(i + 1)
                .map_or(u64::MAX, |next| next.start_ms.max(chunk.modified_ms));
            if chunk.start_ms > to_ms || ends < from_ms {
                continue;
            }
            let Ok(file) = File::open(&chunk.path) else {
                continue;
            };
            let mut reader =
                ChunkReader::new(BufReader::new(MultiGzDecoder::new(BufReader::new(file))));
            while let Some(row) = reader.next_row() {
                if (from_ms..=to_ms).contains(&row.t_ms) {
                    f(row)?;
                }
            }
        }
        Ok(())
    }
}

/// The start time a chunk's file name gives; `None` for any other file.
fn start_of(name: &str) -> Option<u64> {
    let stem = name.strip_suffix(EXTENSION)?;
    let digits = stem.split_once('-').map_or(stem, |(start, n)| {
        if n.bytes().all(|b| b.is_ascii_digit()) {
            start
        } else {
            ""
        }
    });
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn put_str(out: &mut Vec<u8>, text: &str) {
    let bytes = &text.as_bytes()[..text.len().min(u16::MAX as usize)];
    out.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn encode_catalog(out: &mut Vec<u8>) {
    out.push(Track::ALL.len() as u8);
    for track in Track::ALL {
        put_str(out, track.id());
        out.extend_from_slice(&(track.width() as u16).to_le_bytes());
        for series in track.series() {
            put_str(out, &series.id);
        }
    }
}

pub(super) fn encode_row(row: &Row, out: &mut Vec<u8>) {
    out.push(row.track as u8);
    out.extend_from_slice(&row.seq.to_le_bytes());
    out.extend_from_slice(&row.t_ms.to_le_bytes());
    for value in &row.values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

/// One track as a chunk's catalog lists it.
struct Listed {
    track: Option<Track>,
    /// This build's column for each of the chunk's series.
    columns: Vec<Option<usize>>,
}

pub(super) struct ChunkReader<R> {
    input: R,
    listed: Option<Vec<Listed>>,
}

impl<R: Read> ChunkReader<R> {
    pub(super) fn new(input: R) -> Self {
        ChunkReader {
            input,
            listed: None,
        }
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut out = [0; N];
        self.input.read_exact(&mut out).ok()?;
        Some(out)
    }

    fn u16(&mut self) -> Option<u16> {
        self.bytes().map(u16::from_le_bytes)
    }

    fn text(&mut self) -> Option<String> {
        let len = usize::from(self.u16()?);
        let mut bytes = vec![0; len];
        self.input.read_exact(&mut bytes).ok()?;
        String::from_utf8(bytes).ok()
    }

    fn catalog(&mut self) -> Option<Vec<Listed>> {
        if &self.bytes::<4>()? != MAGIC {
            return None;
        }
        let [count] = self.bytes()?;
        (0..count)
            .map(|_| {
                let track = Track::from_id(&self.text()?);
                let width = self.u16()?;
                let columns = (0..width)
                    .map(|_| {
                        let id = self.text()?;
                        Some(track.and_then(|t| t.column(&id)))
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Listed { track, columns })
            })
            .collect()
    }

    /// The next row this build knows the track of; `None` at the end or at damage.
    pub(super) fn next_row(&mut self) -> Option<Row> {
        if self.listed.is_none() {
            self.listed = Some(self.catalog()?);
        }
        loop {
            let [index] = self.bytes()?;
            let seq = u64::from_le_bytes(self.bytes()?);
            let t_ms = u64::from_le_bytes(self.bytes()?);
            let listed = self.listed.as_ref()?.get(usize::from(index))?;
            let (track, width) = (listed.track, listed.columns.len());
            let mut raw = vec![0u8; width * 4];
            self.input.read_exact(&mut raw).ok()?;
            let listed = &self.listed.as_ref()?[usize::from(index)];
            let Some(track) = track else {
                continue;
            };
            let mut values = vec![f32::NAN; track.width()];
            for (column, bytes) in listed.columns.iter().zip(raw.chunks_exact(4)) {
                if let Some(at) = column {
                    values[*at] = f32::from_le_bytes(bytes.try_into().expect("four bytes"));
                }
            }
            return Some(Row {
                track,
                seq,
                t_ms,
                values,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("olt-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn row(seq: u64, t_ms: u64, track: Track) -> Row {
        Row {
            track,
            seq,
            t_ms,
            values: (0..track.width())
                .map(|i| (seq * 1000 + i as u64) as f32)
                .collect(),
        }
    }

    fn read_all(disk: &Disk) -> Vec<Row> {
        let mut rows = Vec::new();
        disk.for_each_row(0, u64::MAX, |r| {
            rows.push(r);
            Ok(())
        })
        .unwrap();
        rows
    }

    #[test]
    fn rows_come_back_as_written_across_members() {
        let dir = temp_dir("roundtrip");
        let mut disk = Disk::open(dir.clone(), 10);
        let first = [row(1, 1000, Track::Scalars), row(2, 1001, Track::Poses)];
        let second = [row(3, 1100, Track::Headset)];
        disk.write(&first).unwrap();
        disk.write(&second).unwrap();
        assert_eq!(disk.chunks().len(), 1, "one chunk, two members");
        let back = read_all(&disk);
        assert_eq!(back, [first.to_vec(), second.to_vec()].concat());
        let mut window = Vec::new();
        disk.for_each_row(1001, 1099, |r| {
            window.push(r.seq);
            Ok(())
        })
        .unwrap();
        assert_eq!(window, [2]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_cut_short_keeps_its_whole_members() {
        let dir = temp_dir("cut");
        let mut disk = Disk::open(dir.clone(), 10);
        disk.write(&[row(1, 1000, Track::Scalars)]).unwrap();
        let first = disk.chunks()[0].bytes as usize;
        disk.write(&[row(2, 1100, Track::Scalars)]).unwrap();
        let path = disk.chunks()[0].path.clone();
        let bytes = fs::read(&path).unwrap();
        let cut = first + (bytes.len() - first) / 2;
        fs::write(&path, &bytes[..cut]).unwrap();
        let back: Vec<u64> = read_all(&disk).iter().map(|r| r.seq).collect();
        assert_eq!(back, [1]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_oldest_chunks_go_first_and_a_lower_cap_trims_at_once() {
        let dir = temp_dir("evict");
        let mut disk = Disk::open(dir.clone(), 1);
        let mut seq = 0;
        // Incompressible values, so the chunks grow at the rate of the rows.
        let mut noise: u32 = 1;
        for second in 0..200u64 {
            let rows: Vec<Row> = (0..30)
                .map(|i| {
                    seq += 1;
                    let mut r = row(seq, second * 1000 + i, Track::Poses);
                    for v in &mut r.values {
                        noise ^= noise << 13;
                        noise ^= noise >> 17;
                        noise ^= noise << 5;
                        *v = f32::from_bits(noise & 0x3fff_ffff);
                    }
                    r
                })
                .collect();
            disk.write(&rows).unwrap();
        }
        let chunks = disk.chunks();
        let total: u64 = chunks.iter().map(|c| c.bytes).sum();
        assert!(total <= 1 << 20, "{total} bytes over the cap");
        assert!(chunks.len() > 1);
        assert!(chunks[0].start_ms > 0, "the first chunk was evicted");
        let newest = read_all(&disk).last().unwrap().seq;
        assert_eq!(newest, seq, "the newest rows stay");

        disk.set_cap(0);
        assert!(disk.chunks().is_empty(), "0 keeps nothing");
        disk.write(&[row(seq + 1, 999_999, Track::Scalars)])
            .unwrap();
        assert!(disk.chunks().is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_clear_deletes_every_chunk_and_the_rows_still_on_their_way() {
        let dir = temp_dir("clear");
        let mut disk = Disk::open(dir.clone(), 10);
        disk.write(&[row(1, 1000, Track::Scalars)]).unwrap();
        fs::write(dir.join("not-a-chunk.txt"), "kept").unwrap();
        disk.clear(2).unwrap();
        assert!(disk.chunks().is_empty());
        disk.write(&[row(2, 1100, Track::Scalars), row(3, 1200, Track::Scalars)])
            .unwrap();
        let back: Vec<u64> = read_all(&disk).iter().map(|r| r.seq).collect();
        assert_eq!(back, [3]);
        assert!(
            dir.join("not-a-chunk.txt").exists(),
            "only chunks are the cache's"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chunk_from_another_catalog_reads_by_id() {
        let mut raw = MAGIC.to_vec();
        raw.push(2);
        put_str(&mut raw, "scalars");
        raw.extend_from_slice(&2u16.to_le_bytes());
        put_str(&mut raw, "gone.series");
        put_str(&mut raw, "link.rtt_ms");
        put_str(&mut raw, "future");
        raw.extend_from_slice(&1u16.to_le_bytes());
        put_str(&mut raw, "x");
        for (index, values) in [(1u8, vec![7.0f32]), (0, vec![1.0, 2.5])] {
            raw.push(index);
            raw.extend_from_slice(&9u64.to_le_bytes());
            raw.extend_from_slice(&5u64.to_le_bytes());
            for v in values {
                raw.extend_from_slice(&v.to_le_bytes());
            }
        }
        let mut reader = ChunkReader::new(&raw[..]);
        let row = reader.next_row().unwrap();
        assert_eq!(
            row.track,
            Track::Scalars,
            "the unknown track's row is skipped"
        );
        assert_eq!(row.values[crate::telemetry::catalog::scalar::RTT], 2.5);
        assert!(row.values[0].is_nan());
        assert!(reader.next_row().is_none());
    }

    #[test]
    fn only_chunk_names_are_chunks() {
        assert_eq!(start_of("1700000000000.olt.gz"), Some(1_700_000_000_000));
        assert_eq!(start_of("1700000000000-2.olt.gz"), Some(1_700_000_000_000));
        for other in ["x.olt.gz", "1-x.olt.gz", "12.olt", "export.tmp", ".olt.gz"] {
            assert_eq!(start_of(other), None, "{other}");
        }
    }
}
