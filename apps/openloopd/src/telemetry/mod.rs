//! Telemetry: everything traceable about the link, the video, the sound, the tracking and the
//! headset, sampled into time series for the desktop app's charts, kept on disk under a size cap,
//! and exported or dumped for bug reports (docs/ARCHITECTURE.md § Telemetry).
//!
//! Hot paths only bump the atomics in [`Counters`] and in each link's `Traffic`; one thread of
//! its own samples them, and the control API's threads read what it recorded.

mod catalog;
mod chunk;
mod dump;
mod export;
mod latency;
mod live;
mod sample;

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use openloop_control::{ExportFormat, SeriesInfo, TelemetryData, TelemetryUsage, TrackInfo};
use openloop_stream::Headset;
use openloop_stream::time::now_ns;

use crate::daemon::Hub;
use crate::log;

pub use sample::{Counters, Unit};

use catalog::{POSE_HZ, SCALAR_HZ, Track};
use chunk::Disk;
use latency::LatencyFile;
use live::{Live, Row};

/// How often the rows sampled since the last write go to disk, as one gzip member.
const FLUSH: Duration = Duration::from_secs(5);
/// Rows kept for the disk while it is busy with an export or a dump; beyond this the oldest go.
const MAX_PENDING: usize = 60 * (POSE_HZ + SCALAR_HZ + 1) as usize;
/// What a dump takes of each log: the end of `openloopd`'s and of each app's.
const DUMP_LOG_BYTES: u64 = 8 << 20;
const DUMP_APP_LOG_BYTES: u64 = 1 << 20;
const DUMP_APP_LOGS: usize = 64;
const DUMP_REPORTS: usize = 100;

/// Where telemetry lives and what a dump gathers besides it.
pub struct Config {
    pub dir: PathBuf,
    pub cap_mb: u32,
    pub app_logs: PathBuf,
    pub reports: PathBuf,
}

/// What a dump takes from the control API.
pub struct DumpExtras {
    pub status: serde_json::Value,
    pub settings_file: PathBuf,
    pub log_file: Option<PathBuf>,
}

pub struct Telemetry {
    live: Mutex<Live>,
    /// Rows sampled and not yet on disk.
    pending: Mutex<Vec<Row>>,
    disk: Mutex<Disk>,
    cap_mb: AtomicU32,
    app_logs: PathBuf,
    reports: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Telemetry {
    /// Opens the cache, trimming it to `config.cap_mb`; nothing is sampled until
    /// [`Telemetry::start`].
    pub fn new(config: Config) -> Arc<Telemetry> {
        Arc::new(Telemetry {
            live: Mutex::default(),
            pending: Mutex::default(),
            disk: Mutex::new(Disk::open(config.dir, config.cap_mb)),
            cap_mb: AtomicU32::new(config.cap_mb),
            app_logs: config.app_logs,
            reports: config.reports,
        })
    }

    /// Samples `hub`'s counters and `headset`'s state on a thread of its own, for as long as
    /// `openloopd` runs, and keeps the latency file at `latency` (`latency.rs`) when given one.
    pub fn start(self: &Arc<Self>, hub: Arc<Hub>, headset: Arc<Headset>, latency: Option<PathBuf>) {
        let telemetry = self.clone();
        let spawned = thread::Builder::new()
            .name("openloopd-telemetry".into())
            .spawn(move || {
                let latency = latency.map(LatencyFile::new);
                telemetry.run(sample::Sampler::new(hub.clone(), headset), &hub, latency)
            });
        if let Err(e) = spawned {
            log!("cannot start telemetry: {e}");
        }
    }

    fn run(&self, mut sampler: sample::Sampler, hub: &Hub, mut latency: Option<LatencyFile>) {
        let period = Duration::from_secs(1) / POSE_HZ;
        let scalars_every = u64::from(POSE_HZ / SCALAR_HZ);
        let mut next = Instant::now();
        let mut last_flush = next;
        let mut failing = false;
        for tick in 0u64..=u64::MAX {
            let now = Instant::now();
            let t_ms = log::unix_ms();
            let seen = sampler.look();
            if let Some(values) = sampler.poses(&seen) {
                self.record(Track::Poses, t_ms, values);
            }
            if tick % scalars_every == 0 {
                let values = sampler.scalars(&seen, now);
                self.record(Track::Scalars, t_ms, values);
            }
            if let Some((values, at_ms)) = sampler.client_stats(&seen, t_ms) {
                self.record(Track::Headset, at_ms, values);
            }
            if let Some(file) = latency.as_mut() {
                let write = tick % latency::WRITE_EVERY == latency::WRITE_EVERY - 1;
                file.tick(&seen, hub.foreground_display_latency_ns(), now_ns(), write);
            }
            if now.duration_since(last_flush) >= FLUSH {
                last_flush = now;
                // An export or a dump holds the disk; the rows wait for the next turn.
                if let Ok(mut disk) = self.disk.try_lock() {
                    match self.flush(&mut disk) {
                        Ok(()) => failing = false,
                        Err(e) if !failing => {
                            failing = true;
                            log!("telemetry: cannot write to {}: {e}", disk.dir().display());
                        }
                        Err(_) => {}
                    }
                }
            }
            next += period;
            let now = Instant::now();
            if next + 2 * period < now {
                next = now;
            }
            thread::sleep(next.saturating_duration_since(now));
        }
    }

    fn record(&self, track: Track, t_ms: u64, values: Vec<f32>) {
        let row = lock(&self.live).push(track, t_ms, values);
        let mut pending = lock(&self.pending);
        if pending.len() >= MAX_PENDING {
            pending.remove(0);
        }
        pending.push(row);
    }

    fn flush(&self, disk: &mut Disk) -> io::Result<()> {
        let rows = std::mem::take(&mut *lock(&self.pending));
        disk.write(&rows)
    }

    pub fn tracks(&self) -> Vec<TrackInfo> {
        catalog::tracks()
    }

    pub fn series(&self) -> Vec<SeriesInfo> {
        catalog::infos()
    }

    pub fn cap_mb(&self) -> u32 {
        self.cap_mb.load(Ordering::Relaxed)
    }

    /// Applies at once: the cache is trimmed to the new cap before this returns.
    pub fn set_cap_mb(&self, cap_mb: u32) {
        if self.cap_mb.swap(cap_mb, Ordering::Relaxed) != cap_mb {
            log!("telemetry cache capped at {cap_mb} MB");
        }
        lock(&self.disk).set_cap(cap_mb);
    }

    pub fn query(
        &self,
        since: Option<u64>,
        series: Option<&[String]>,
        max_points: u32,
    ) -> TelemetryData {
        let max = max_points.clamp(1, openloop_control::MAX_POINTS) as usize;
        lock(&self.live).query(since, series, max)
    }

    pub fn usage(&self) -> TelemetryUsage {
        let disk = lock(&self.disk);
        let chunks = disk.chunks();
        let live = lock(&self.live);
        TelemetryUsage {
            dir: disk.dir().to_owned(),
            bytes: chunks.iter().map(|c| c.bytes).sum(),
            chunks: chunks.len() as u32,
            oldest_ms: chunks.first().map(|c| c.start_ms),
            newest_ms: disk.newest_ms(&chunks),
            cap_mb: disk.cap_mb(),
            live_window_s: (live::WINDOW_MS / 1000) as u32,
            live_oldest_ms: live.oldest_ms(),
        }
    }

    /// Deletes every chunk and empties the live window.
    pub fn clear(&self) -> Result<String, String> {
        let mut disk = lock(&self.disk);
        let through = {
            let mut live = lock(&self.live);
            live.clear();
            live.seq()
        };
        lock(&self.pending).clear();
        let usage_before: u64 = disk.chunks().iter().map(|c| c.bytes).sum();
        disk.clear(through).map_err(|e| {
            format!(
                "Cannot delete the telemetry in {}: {e}",
                disk.dir().display()
            )
        })?;
        log!("telemetry cleared ({} kB)", usage_before / 1000);
        Ok(format!(
            "Deleted {:.1} MB of telemetry.",
            usage_before as f64 / 1e6
        ))
    }

    /// Writes the rows from `from_ms` to `to_ms` to `out` in `format`; the rows written.
    fn export_into(
        &self,
        disk: &mut Disk,
        out: impl io::Write,
        format: ExportFormat,
        range: (Option<u64>, Option<u64>),
        series: Option<&[String]>,
    ) -> io::Result<u64> {
        let (from, to) = (range.0.unwrap_or(0), range.1.unwrap_or(u64::MAX));
        let mut writer = export::Writer::start(
            out,
            format,
            export::Columns::select(series),
            &export::Range {
                from_ms: range.0,
                to_ms: range.1,
                exported_ms: log::unix_ms(),
            },
        )?;
        // A disk that cannot be written is not the export's failure: what it holds, or else the
        // live window, is exported.
        let _ = self.flush(disk);
        if disk.cap_mb() > 0 && !disk.chunks().is_empty() {
            disk.for_each_row(from, to, |row| writer.row(&row))?;
        } else {
            let rows = lock(&self.live).rows(from, to);
            for row in &rows {
                writer.row(row)?;
            }
        }
        Ok(writer.finish()?.0)
    }

    /// Exports to `path`, which must be a `.json` or `.csv` file as `format` says; the path and
    /// its size.
    pub fn export(
        &self,
        from_ms: Option<u64>,
        to_ms: Option<u64>,
        format: ExportFormat,
        path: &Path,
        series: Option<&[String]>,
    ) -> Result<(PathBuf, u64), String> {
        let extension = match format {
            ExportFormat::Json => ".json",
            ExportFormat::Csv => ".csv",
        };
        let mut disk = lock(&self.disk);
        check_target(path, &[extension], disk.dir())?;
        if series.is_some() && export::Columns::select(series).is_empty() {
            return Err("None of the series asked for exists.".into());
        }
        let rows = write_whole(path, |file| {
            self.export_into(
                &mut disk,
                BufWriter::new(file),
                format,
                (from_ms, to_ms),
                series,
            )
        })
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        let bytes = fs::metadata(path).map_or(0, |m| m.len());
        log!(
            "telemetry: exported {rows} rows to {} ({} kB)",
            path.display(),
            bytes / 1000
        );
        Ok((path.to_owned(), bytes))
    }

    /// A `.tar.gz` for a bug report at `path`: `openloopd`'s log, the apps' logs and the
    /// session reports written in the range, the status, the settings and the telemetry.
    pub fn dump(
        &self,
        from_ms: Option<u64>,
        to_ms: Option<u64>,
        path: &Path,
        extras: &DumpExtras,
    ) -> Result<(PathBuf, u64), String> {
        let mut disk = lock(&self.disk);
        check_target(path, &[".tar.gz", ".tgz"], disk.dir())?;
        let failed = |e: io::Error| format!("Cannot write {}: {e}", path.display());
        let mut scratch = path.as_os_str().to_owned();
        scratch.push(".telemetry.partial");
        let scratch = PathBuf::from(scratch);
        let exported = File::create(&scratch).and_then(|file| {
            self.export_into(
                &mut disk,
                BufWriter::new(file),
                ExportFormat::Json,
                (from_ms, to_ms),
                None,
            )
        });
        drop(disk);
        if let Err(e) = exported {
            let _ = fs::remove_file(&scratch);
            return Err(failed(e));
        }
        let now_ms = log::unix_ms();
        let stamp = log::file_stamp();
        let written = write_whole(path, |file| {
            let mut archive = dump::Archive::new(
                BufWriter::new(file),
                &format!("openloop-dump-{stamp}"),
                now_ms / 1000,
            );
            let mut contents = Vec::new();
            let mut add = |archive: &mut dump::Archive<_>, name: String, bytes: &[u8]| {
                contents.push(name.clone());
                archive.add(&name, bytes)
            };
            let json =
                |value: &serde_json::Value| serde_json::to_vec_pretty(value).unwrap_or_default();
            add(&mut archive, "status.json".into(), &json(&extras.status))?;
            if let Ok(settings) = fs::read(&extras.settings_file) {
                add(&mut archive, "settings.json".into(), &settings)?;
            }
            if let Some(log_file) = &extras.log_file
                && let Ok(tail) = tail(log_file, DUMP_LOG_BYTES)
            {
                add(&mut archive, "openloopd.log".into(), &tail)?;
            }
            let in_range = |modified_ms: u64| from_ms.is_none_or(|from| modified_ms >= from);
            for (file, _) in newest_files(&self.app_logs, ".log", DUMP_APP_LOGS, &in_range) {
                if let (Some(name), Ok(tail)) = (file.file_name(), tail(&file, DUMP_APP_LOG_BYTES))
                {
                    add(
                        &mut archive,
                        format!("apps/{}", name.to_string_lossy()),
                        &tail,
                    )?;
                }
            }
            let reported = |modified_ms: u64| {
                in_range(modified_ms)
                    && to_ms.is_none_or(|to| modified_ms <= to.saturating_add(60_000))
            };
            for (file, _) in newest_files(&self.reports, ".json", DUMP_REPORTS, &reported) {
                if let (Some(name), Ok(bytes)) = (file.file_name(), fs::read(&file)) {
                    add(
                        &mut archive,
                        format!("sessions/{}", name.to_string_lossy()),
                        &bytes,
                    )?;
                }
            }
            let mut telemetry = File::open(&scratch)?;
            let size = telemetry.metadata()?.len();
            archive.add_from("telemetry.json", size, &mut telemetry)?;
            contents.push("telemetry.json".into());
            let manifest = serde_json::json!({
                "openloopd": env!("CARGO_PKG_VERSION"),
                "pid": std::process::id(),
                "dumped_ms": now_ms,
                "from_ms": from_ms,
                "to_ms": to_ms,
                "contents": contents,
            });
            archive.add("manifest.json", &json(&manifest))?;
            io::Write::flush(&mut archive.finish()?)
        });
        let _ = fs::remove_file(&scratch);
        written.map_err(failed)?;
        let bytes = fs::metadata(path).map_or(0, |m| m.len());
        log!(
            "telemetry: dump written to {} ({} kB)",
            path.display(),
            bytes / 1000
        );
        Ok((path.to_owned(), bytes))
    }
}

/// Writes `path` through `<path>.partial`, renamed into place only when `write` succeeds.
fn write_whole<T>(path: &Path, write: impl FnOnce(File) -> io::Result<T>) -> io::Result<T> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let result = File::create(&partial)
        .and_then(write)
        .and_then(|value| fs::rename(&partial, path).map(|()| value));
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Refuses a path the app should not have passed: relative, with `..`, without one of
/// `extensions`, in a folder that does not exist, onto anything but a regular file, or inside
/// the cache itself.
fn check_target(path: &Path, extensions: &[&str], cache: &Path) -> Result<(), String> {
    let shown = path.display();
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(format!("{shown} is not an absolute path."));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !extensions
        .iter()
        .any(|e| name.len() > e.len() && name.ends_with(e))
    {
        return Err(format!(
            "{shown} must be named {}.",
            extensions
                .iter()
                .map(|e| format!("*{e}"))
                .collect::<Vec<_>>()
                .join(" or ")
        ));
    }
    let parent = path.parent().unwrap_or(Path::new("/"));
    let folder = fs::canonicalize(parent)
        .ok()
        .filter(|p| p.is_dir())
        .ok_or_else(|| format!("The folder {} does not exist.", parent.display()))?;
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => {
            return Err(format!("{shown} exists and is not a file."));
        }
        _ => {}
    }
    if let Ok(cache) = fs::canonicalize(cache)
        && folder.starts_with(cache)
    {
        return Err(format!("{shown} is inside the telemetry cache."));
    }
    Ok(())
}

/// The last `max` bytes of the file at `path`, from the start of a line.
fn tail(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(max);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes)?;
    if start > 0
        && let Some(newline) = bytes.iter().position(|&b| b == b'\n')
    {
        bytes.drain(..=newline);
    }
    Ok(bytes)
}

/// The newest `limit` files in `dir` ending in `suffix` whose modification time `keep` takes,
/// with that time in Unix ms.
fn newest_files(
    dir: &Path,
    suffix: &str,
    limit: usize,
    keep: &dyn Fn(u64) -> bool,
) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, u64)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(suffix))
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(fs::Metadata::is_file)?;
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some((e.path(), modified.as_millis() as u64))
        })
        .filter(|(_, modified)| keep(*modified))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    files.truncate(limit);
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("olt-mod-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // The canonical form, as /tmp is a symlink on macOS.
        fs::canonicalize(dir).unwrap()
    }

    fn telemetry(dir: &Path, cap_mb: u32) -> Arc<Telemetry> {
        Telemetry::new(Config {
            dir: dir.join("cache"),
            cap_mb,
            app_logs: dir.join("app-logs"),
            reports: dir.join("sessions"),
        })
    }

    fn scalars(rtt: f32) -> Vec<f32> {
        let mut row = vec![f32::NAN; Track::Scalars.width()];
        row[catalog::scalar::RTT] = rtt;
        row
    }

    #[test]
    fn targets_are_checked_before_anything_is_written() {
        let dir = temp("targets");
        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(dir.join("folder.csv")).unwrap();
        let ok = dir.join("out.csv");
        assert!(check_target(&ok, &[".csv"], &cache).is_ok());
        fs::write(&ok, "old").unwrap();
        assert!(
            check_target(&ok, &[".csv"], &cache).is_ok(),
            "a file may be replaced"
        );
        for bad in [
            PathBuf::from("relative.csv"),
            dir.join("../x.csv"),
            dir.join("out.json"),
            dir.join(".csv"),
            dir.join("missing/out.csv"),
            dir.join("folder.csv"),
            cache.join("in-cache.csv"),
        ] {
            assert!(
                check_target(&bad, &[".csv"], &cache).is_err(),
                "{}",
                bad.display()
            );
        }
        std::os::unix::fs::symlink(&ok, dir.join("link.csv")).unwrap();
        assert!(check_target(&dir.join("link.csv"), &[".csv"], &cache).is_err());
        assert!(check_target(&dir.join("d.TAR.GZ"), &[".tar.gz", ".tgz"], &cache).is_ok());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_export_reads_the_disk_or_the_live_window() {
        let dir = temp("export");
        let t = telemetry(&dir, 10);
        for i in 0..5 {
            t.record(Track::Scalars, 1000 + i * 100, scalars(i as f32));
        }
        let out = dir.join("all.csv");
        let (path, bytes) = t
            .export(Some(1100), Some(1300), ExportFormat::Csv, &out, None)
            .unwrap();
        assert_eq!(path, out);
        assert!(bytes > 0);
        let text = fs::read_to_string(&out).unwrap();
        assert_eq!(text.lines().count(), 4, "a header and three rows: {text}");
        assert!(
            t.usage().chunks == 1 && t.usage().bytes > 0,
            "the export flushed to disk"
        );
        assert!(!dir.join("all.csv.partial").exists());

        let memory_only = telemetry(&temp("export-memory"), 0);
        memory_only.record(Track::Scalars, 5, scalars(2.5));
        let out = dir.join("memory.json");
        memory_only
            .export(
                None,
                None,
                ExportFormat::Json,
                &out,
                Some(&["link.rtt_ms".into()]),
            )
            .unwrap();
        let doc: serde_json::Value = serde_json::from_slice(&fs::read(&out).unwrap()).unwrap();
        assert_eq!(doc["rows"][0], serde_json::json!([0, 5, 2.5]));
        assert_eq!(memory_only.usage().chunks, 0);
        assert!(
            memory_only
                .export(
                    None,
                    None,
                    ExportFormat::Json,
                    &dir.join("none.json"),
                    Some(&["nope".into()])
                )
                .is_err()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cap_applies_at_once_and_a_clear_empties_everything() {
        let dir = temp("cap");
        let t = telemetry(&dir, 10);
        t.record(Track::Scalars, 1000, scalars(1.0));
        t.flush(&mut lock(&t.disk)).unwrap();
        assert_eq!(t.usage().chunks, 1);
        assert_eq!(t.usage().oldest_ms, Some(1000));
        t.set_cap_mb(0);
        assert_eq!(t.usage().chunks, 0);
        assert_eq!(t.cap_mb(), 0);
        t.set_cap_mb(10);
        t.record(Track::Scalars, 2000, scalars(2.0));
        t.flush(&mut lock(&t.disk)).unwrap();
        assert_eq!(t.usage().chunks, 1);
        let seq = t.query(None, None, 100).seq;
        t.clear().unwrap();
        let usage = t.usage();
        assert_eq!(
            (usage.chunks, usage.bytes, usage.live_oldest_ms),
            (0, 0, None)
        );
        let after = t.query(Some(seq), None, 100);
        assert!(after.tracks.iter().all(|track| track.t_ms.is_empty()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_dump_holds_the_logs_the_reports_and_the_telemetry() {
        let dir = temp("dump");
        let t = telemetry(&dir, 10);
        t.record(Track::Scalars, log::unix_ms(), scalars(3.0));
        fs::create_dir_all(dir.join("app-logs")).unwrap();
        fs::write(dir.join("app-logs/kenbu.log"), "app line\n").unwrap();
        fs::create_dir_all(dir.join("sessions")).unwrap();
        fs::write(dir.join("sessions/1-kenbu-1.json"), "{}").unwrap();
        fs::write(dir.join("openloopd.log"), "daemon line\n").unwrap();
        let extras = DumpExtras {
            status: serde_json::json!({"pid": 1}),
            settings_file: dir.join("missing-settings.json"),
            log_file: Some(dir.join("openloopd.log")),
        };
        let out = dir.join("dump.tar.gz");
        assert!(t.dump(None, None, &dir.join("dump.zip"), &extras).is_err());
        t.dump(None, None, &out, &extras).unwrap();
        let listed = std::process::Command::new("tar")
            .arg("-tzf")
            .arg(&out)
            .output()
            .unwrap();
        let names = String::from_utf8(listed.stdout).unwrap();
        for name in [
            "status.json",
            "openloopd.log",
            "apps/kenbu.log",
            "sessions/1-kenbu-1.json",
            "telemetry.json",
            "manifest.json",
        ] {
            assert!(
                names.lines().any(|l| l.ends_with(&format!("/{name}"))),
                "{name} in {names}"
            );
        }
        assert!(
            !names.contains("settings.json"),
            "no settings file, no entry"
        );
        assert!(!dir.join("dump.tar.gz.telemetry.partial").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tail_starts_on_a_line() {
        let dir = temp("tail");
        let path = dir.join("log");
        fs::write(&path, "first line\nsecond\nthird\n").unwrap();
        assert_eq!(tail(&path, 100).unwrap(), b"first line\nsecond\nthird\n");
        assert_eq!(tail(&path, 10).unwrap(), b"third\n");
        let _ = fs::remove_dir_all(dir);
    }
}
