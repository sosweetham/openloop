//! The latency file: how far the app in front is behind its player while it streams, for apps
//! that judge the player's motion against what was on screen (docs/ARCHITECTURE.md § Time). The
//! telemetry thread keeps it, never a real-time one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use openloop_stream::latency::pose_lag_ns;

use super::sample::Seen;

/// The file is rewritten this often while an app streams, in telemetry ticks.
pub const WRITE_EVERY: u64 = 30;
/// A lateness report older than this no longer describes the frames.
const LATENESS_FRESH_NS: i64 = 3_000_000_000;

/// Keeps the file while the session in front runs with tracking arriving, and removes it when
/// that stops, so an app never reads a figure from another time.
pub struct LatencyFile {
    path: PathBuf,
    /// `now - sample time` over the ticks since the last write.
    age_sum_ns: i64,
    ages: i64,
    present: bool,
}

/// What one write holds, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub display_latency_ms: f64,
    pub lateness_ms: f64,
    pub sample_age_ms: f64,
    pub pose_lag_ms: f64,
}

fn ms(ns: i64) -> f64 {
    ns as f64 / 1e6
}

impl LatencyFile {
    pub fn new(path: PathBuf) -> LatencyFile {
        LatencyFile {
            path,
            age_sum_ns: 0,
            ages: 0,
            present: true,
        }
    }

    /// One telemetry tick: `display_latency_ns` is the running session in front's, `now_ns` the
    /// Mac clock. Every `WRITE_EVERY` ticks (`write`) the file is rewritten or removed.
    pub fn tick(&mut self, seen: &Seen, display_latency_ns: Option<i64>, now_ns: i64, write: bool) {
        let sample = seen.live_sample_mac_ns();
        if let (Some(sample), Some(_)) = (sample, display_latency_ns) {
            self.age_sum_ns += now_ns - sample;
            self.ages += 1;
        }
        if !write {
            return;
        }
        let figures = match (display_latency_ns, self.ages) {
            (Some(latency), ages) if ages > 0 => {
                let lateness = seen
                    .lateness_ms(now_ns)
                    .map_or(0, |ms| (f64::from(ms) * 1e6) as i64);
                Some(figures(latency, lateness, self.age_sum_ns / ages))
            }
            _ => None,
        };
        self.age_sum_ns = 0;
        self.ages = 0;
        // A failed write is tried again next time; the file is a hint, never a contract to keep.
        match figures {
            Some(figures) => {
                if write_atomically(&self.path, &json(&figures, crate::log::unix_ms())).is_ok() {
                    self.present = true;
                }
            }
            None if self.present => match fs::remove_file(&self.path) {
                Ok(()) => self.present = false,
                Err(e) if e.kind() == io::ErrorKind::NotFound => self.present = false,
                Err(_) => {}
            },
            None => {}
        }
    }
}

pub fn figures(display_latency_ns: i64, lateness_ns: i64, sample_age_ns: i64) -> Figures {
    Figures {
        display_latency_ms: ms(display_latency_ns),
        lateness_ms: ms(lateness_ns),
        sample_age_ms: ms(sample_age_ns),
        pose_lag_ms: ms(pose_lag_ns(display_latency_ns, lateness_ns, sample_age_ns)),
    }
}

fn json(figures: &Figures, unix_ms: u64) -> String {
    let round = |v: f64| (v * 10.0).round() / 10.0;
    serde_json::json!({
        "format": "openloop-latency",
        "version": 1,
        "updated_unix_ms": unix_ms,
        "display_latency_ms": round(figures.display_latency_ms),
        "lateness_ms": round(figures.lateness_ms),
        "sample_age_ms": round(figures.sample_age_ms),
        "pose_lag_ms": round(figures.pose_lag_ms),
    })
    .to_string()
}

fn write_atomically(path: &Path, contents: &str) -> io::Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    fs::write(&partial, contents)?;
    fs::rename(&partial, path)
}

impl Seen {
    /// The headset's mean lateness while its report is fresh at `now_ns`.
    fn lateness_ms(&self, now_ns: i64) -> Option<f32> {
        self.lateness_report()
            .filter(|&(ms, at)| ms.is_finite() && now_ns - at <= LATENESS_FRESH_NS)
            .map(|(ms, _)| ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("olt-latency-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("latency.json")
    }

    #[test]
    fn the_figures_add_up_to_the_pose_lag() {
        let f = figures(63_000_000, 1_000_000, -7_000_000);
        assert_eq!(f.pose_lag_ms, 57.0);
        assert_eq!(f.display_latency_ms, 63.0);
        let text = json(&f, 1234);
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["format"], "openloop-latency");
        assert_eq!(value["version"], 1);
        assert_eq!(value["updated_unix_ms"], 1234);
        assert_eq!(value["pose_lag_ms"], 57.0);
    }

    #[test]
    fn the_file_is_written_while_an_app_streams_and_removed_after() {
        let path = temp("lifecycle");
        let mut file = LatencyFile::new(path.clone());
        let streaming = Seen::streaming(1_000_000_000, (2.0, 990_000_000));
        for tick in 1..=WRITE_EVERY {
            file.tick(
                &streaming,
                Some(60_000_000),
                1_005_000_000,
                tick == WRITE_EVERY,
            );
        }
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["display_latency_ms"], 60.0);
        assert_eq!(value["lateness_ms"], 2.0);
        assert_eq!(value["sample_age_ms"], 5.0);
        assert_eq!(value["pose_lag_ms"], 67.0);

        // No session in front: the figure would be from another time.
        file.tick(&streaming, None, 1_005_000_000, true);
        assert!(!path.exists());
        file.tick(&streaming, None, 1_005_000_000, true);
        assert!(!path.exists());
    }

    #[test]
    fn a_stale_lateness_report_counts_as_none() {
        let path = temp("stale");
        let mut file = LatencyFile::new(path.clone());
        let now = 10_000_000_000;
        let streaming = Seen::streaming(now, (30.0, now - 2 * LATENESS_FRESH_NS));
        file.tick(&streaming, Some(40_000_000), now, true);
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["lateness_ms"], 0.0);
        assert_eq!(value["pose_lag_ms"], 40.0);
    }

    #[test]
    fn without_tracking_there_is_no_file() {
        let path = temp("untracked");
        fs::write(&path, "left over").unwrap();
        let mut file = LatencyFile::new(path.clone());
        file.tick(&Seen::default(), Some(40_000_000), 1, true);
        assert!(!path.exists());
    }
}
