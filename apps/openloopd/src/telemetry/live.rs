//! The live window: the last [`WINDOW_MS`] of every track in memory, columnar, for the desktop
//! app's charts. Rows of all tracks share one sequence, so a poller asks for what came after the
//! last row it saw.

use std::collections::VecDeque;

use openloop_control::{SeriesValues, TelemetryData, TrackData};

use super::catalog::Track;

/// How far back the live window reaches.
pub const WINDOW_MS: u64 = 10 * 60 * 1000;

/// One sampled row, as the sampler makes it and the disk stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub track: Track,
    pub seq: u64,
    /// Unix time in milliseconds.
    pub t_ms: u64,
    /// One per series of `track`, NaN where there was no value.
    pub values: Vec<f32>,
}

struct Ring {
    track: Track,
    seq: VecDeque<u64>,
    t_ms: VecDeque<u64>,
    /// `track.width()` values per row.
    values: VecDeque<f32>,
}

impl Ring {
    fn new(track: Track) -> Ring {
        Ring {
            track,
            seq: VecDeque::new(),
            t_ms: VecDeque::new(),
            values: VecDeque::new(),
        }
    }

    fn len(&self) -> usize {
        self.seq.len()
    }

    /// Drops the oldest row; its sequence number.
    fn pop(&mut self) -> Option<u64> {
        let seq = self.seq.pop_front()?;
        self.t_ms.pop_front();
        self.values.drain(..self.track.width());
        Some(seq)
    }

    fn clear(&mut self) {
        self.seq.clear();
        self.t_ms.clear();
        self.values.clear();
    }
}

pub struct Live {
    rings: Vec<Ring>,
    /// The sequence number the next row takes; never reused within a run.
    next_seq: u64,
    /// Rows up to this sequence number have been dropped from the window.
    dropped_through: u64,
}

impl Default for Live {
    fn default() -> Live {
        Live {
            rings: Track::ALL.into_iter().map(Ring::new).collect(),
            next_seq: 1,
            dropped_through: 0,
        }
    }
}

impl Live {
    /// Adds a row of `track` at `t_ms` and forgets rows older than the window; the row as
    /// numbered.
    pub fn push(&mut self, track: Track, t_ms: u64, values: Vec<f32>) -> Row {
        debug_assert_eq!(values.len(), track.width());
        let seq = self.next_seq;
        self.next_seq += 1;
        let ring = &mut self.rings[track as usize];
        ring.seq.push_back(seq);
        ring.t_ms.push_back(t_ms);
        ring.values.extend(values.iter().copied());
        let horizon = t_ms.saturating_sub(WINDOW_MS);
        for ring in &mut self.rings {
            while ring.t_ms.front().is_some_and(|&t| t < horizon) {
                if let Some(dropped) = ring.pop() {
                    self.dropped_through = self.dropped_through.max(dropped);
                }
            }
        }
        Row {
            track,
            seq,
            t_ms,
            values,
        }
    }

    pub fn clear(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.dropped_through = self.next_seq - 1;
    }

    /// The newest row's sequence number, 0 before any.
    pub fn seq(&self) -> u64 {
        self.next_seq - 1
    }

    pub fn oldest_ms(&self) -> Option<u64> {
        self.rings
            .iter()
            .filter_map(|r| r.t_ms.front().copied())
            .min()
    }

    /// Every row in the window from `from_ms` to `to_ms`, in sequence order.
    pub fn rows(&self, from_ms: u64, to_ms: u64) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .rings
            .iter()
            .flat_map(|ring| {
                let width = ring.track.width();
                (0..ring.len())
                    .filter(move |&i| (from_ms..=to_ms).contains(&ring.t_ms[i]))
                    .map(move |i| Row {
                        track: ring.track,
                        seq: ring.seq[i],
                        t_ms: ring.t_ms[i],
                        values: ring
                            .values
                            .range(i * width..(i + 1) * width)
                            .copied()
                            .collect(),
                    })
            })
            .collect();
        rows.sort_by_key(|r| r.seq);
        rows
    }

    /// The rows after `since` of the series `wanted` names (all when `None`), at most
    /// `max_points` per track. A `since` beyond the newest row is from another run of
    /// `openloopd` and is answered as if it were `None`.
    pub fn query(
        &self,
        since: Option<u64>,
        wanted: Option<&[String]>,
        max_points: usize,
    ) -> TelemetryData {
        let since = since.filter(|&s| s <= self.seq());
        let mut gap = since.is_some_and(|s| s < self.dropped_through);
        let mut tracks = Vec::new();
        for ring in &self.rings {
            let columns: Vec<usize> = match wanted {
                None => (0..ring.track.width()).collect(),
                Some(ids) => ids.iter().filter_map(|id| ring.track.column(id)).collect(),
            };
            if columns.is_empty() {
                continue;
            }
            let first = since.map_or(0, |s| ring.seq.partition_point(|&q| q <= s));
            let count = ring.len() - first;
            let stride = count.div_ceil(max_points.max(1)).max(1);
            gap |= since.is_some() && stride > 1;
            // Every stride-th row counting back from the newest, so the newest is always in.
            let rows: Vec<usize> = (first..ring.len())
                .filter(|i| (ring.len() - 1 - i) % stride == 0)
                .collect();
            let width = ring.track.width();
            let series = ring.track.series();
            tracks.push(TrackData {
                track: ring.track.id().to_owned(),
                t_ms: rows.iter().map(|&i| ring.t_ms[i]).collect(),
                series: columns
                    .iter()
                    .map(|&c| SeriesValues {
                        id: series[c].id.clone(),
                        values: rows
                            .iter()
                            .map(|&i| Some(ring.values[i * width + c]).filter(|v| v.is_finite()))
                            .collect(),
                    })
                    .collect(),
            });
        }
        TelemetryData {
            seq: self.seq(),
            gap,
            tracks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scalars(v: f32) -> Vec<f32> {
        let mut row = vec![f32::NAN; Track::Scalars.width()];
        row[0] = v;
        row
    }

    #[test]
    fn a_poller_gets_what_came_after_its_last_row() {
        let mut live = Live::default();
        for i in 0..5 {
            live.push(Track::Scalars, 1000 + i * 100, scalars(i as f32));
        }
        let all = live.query(None, None, 1000);
        assert_eq!(all.seq, 5);
        assert!(!all.gap);
        assert_eq!(all.tracks.len(), 3, "every track, empty or not");
        let scalars_track = &all.tracks[0];
        assert_eq!(scalars_track.t_ms, [1000, 1100, 1200, 1300, 1400]);
        assert_eq!(
            scalars_track.series[0].values,
            [Some(0.0), Some(1.0), Some(2.0), Some(3.0), Some(4.0)]
        );
        assert_eq!(scalars_track.series[1].values, [None; 5], "NaN is no value");

        let wanted = ["link.up".to_owned(), "nonsense".to_owned()];
        let later = live.query(Some(3), Some(&wanted), 1000);
        assert_eq!(later.tracks.len(), 1, "only tracks with a wanted series");
        assert_eq!(later.tracks[0].t_ms, [1300, 1400]);
        assert_eq!(later.tracks[0].series.len(), 1);
        assert!(live.query(Some(5), None, 1000).tracks[0].t_ms.is_empty());
        let restarted = live.query(Some(99), None, 1000);
        assert_eq!(
            restarted.tracks[0].t_ms.len(),
            5,
            "a stale since is a fresh start"
        );
    }

    #[test]
    fn thinning_keeps_the_newest_row_and_says_so() {
        let mut live = Live::default();
        for i in 0..10 {
            live.push(Track::Scalars, i * 100, scalars(i as f32));
        }
        let thin = live.query(None, None, 3);
        assert_eq!(thin.tracks[0].t_ms, [100, 500, 900]);
        assert!(!thin.gap, "a full read replaces anyway");
        assert!(live.query(Some(1), None, 3).gap);
        assert!(!live.query(Some(8), None, 3).gap);
    }

    #[test]
    fn rows_age_out_of_the_window() {
        let mut live = Live::default();
        live.push(Track::Scalars, 1_000, scalars(1.0));
        live.push(Track::Poses, 2_000, vec![0.0; Track::Poses.width()]);
        live.push(Track::Scalars, 2_000 + WINDOW_MS, scalars(2.0));
        assert_eq!(live.oldest_ms(), Some(2_000));
        assert!(
            live.query(Some(0), None, 100).gap,
            "row 1 was dropped unseen"
        );
        assert!(!live.query(Some(1), None, 100).gap);
        assert_eq!(live.rows(0, u64::MAX).len(), 2);
        live.clear();
        assert_eq!(live.oldest_ms(), None);
        assert!(live.query(Some(3), None, 100).tracks[0].t_ms.is_empty());
        assert_eq!(live.push(Track::Scalars, 5, scalars(0.0)).seq, 4);
    }
}
