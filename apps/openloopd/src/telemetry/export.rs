//! Telemetry written out for people and tools, row by row so a long range never sits in memory
//! (docs/ARCHITECTURE.md § Telemetry):
//! - CSV: a header `t_ms,track,<every series>`, then a row per sample that fills the columns
//!   of its own track and leaves the others empty;
//! - JSON: `{"format": "openloop-telemetry", "version": 1, ..., "series": [catalog],
//!   "tracks": [{"id", "rate_hz", "columns"}], "rows": [[track index, t_ms, values...]]}`,
//!   `null` for no value.

use std::io::{self, Write};

use openloop_control::{ExportFormat, SeriesInfo};
use serde_json::json;

use super::catalog::{self, Track};
use super::live::Row;

/// The series an export carries, by track; tracks with none are left out.
pub struct Columns {
    tracks: Vec<(Track, Vec<usize>)>,
}

impl Columns {
    /// Every series when `wanted` is `None`; unknown ids are ignored.
    pub fn select(wanted: Option<&[String]>) -> Columns {
        let tracks = Track::ALL
            .into_iter()
            .map(|track| {
                let columns = match wanted {
                    None => (0..track.width()).collect(),
                    Some(ids) => ids.iter().filter_map(|id| track.column(id)).collect(),
                };
                (track, columns)
            })
            .filter(|(_, columns): &(Track, Vec<usize>)| !columns.is_empty())
            .collect();
        Columns { tracks }
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    fn index(&self, track: Track) -> Option<usize> {
        self.tracks.iter().position(|(t, _)| *t == track)
    }
}

/// The time range and moment an export describes, for its header.
pub struct Range {
    pub from_ms: Option<u64>,
    pub to_ms: Option<u64>,
    pub exported_ms: u64,
}

pub struct Writer<W: Write> {
    out: W,
    format: ExportFormat,
    columns: Columns,
    rows: u64,
}

fn value(out: &mut impl Write, v: f32, missing: &str) -> io::Result<()> {
    if v.is_finite() {
        write!(out, "{v}")
    } else {
        out.write_all(missing.as_bytes())
    }
}

impl<W: Write> Writer<W> {
    pub fn start(
        mut out: W,
        format: ExportFormat,
        columns: Columns,
        range: &Range,
    ) -> io::Result<Self> {
        match format {
            ExportFormat::Csv => {
                out.write_all(b"t_ms,track")?;
                for (track, cols) in &columns.tracks {
                    for &c in cols {
                        write!(out, ",{}", track.series()[c].id)?;
                    }
                }
                out.write_all(b"\n")?;
            }
            ExportFormat::Json => {
                let infos: Vec<SeriesInfo> = catalog::infos()
                    .into_iter()
                    .filter(|info| {
                        Track::from_id(&info.track).is_some_and(|t| {
                            columns.index(t).is_some_and(|at| {
                                columns.tracks[at]
                                    .1
                                    .iter()
                                    .any(|&c| t.series()[c].id == info.id)
                            })
                        })
                    })
                    .collect();
                let tracks: Vec<serde_json::Value> = columns
                    .tracks
                    .iter()
                    .map(|(track, cols)| {
                        json!({
                            "id": track.id(),
                            "rate_hz": track.rate_hz(),
                            "columns": cols.iter().map(|&c| &track.series()[c].id).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                let head = json!({
                    "format": "openloop-telemetry",
                    "version": 1,
                    "from_ms": range.from_ms,
                    "to_ms": range.to_ms,
                    "exported_ms": range.exported_ms,
                    "series": infos,
                    "tracks": tracks,
                });
                let text = serde_json::to_string(&head).map_err(io::Error::other)?;
                // The object is left open for the rows.
                out.write_all(&text.as_bytes()[..text.len() - 1])?;
                out.write_all(b",\"rows\":[")?;
            }
        }
        Ok(Writer {
            out,
            format,
            columns,
            rows: 0,
        })
    }

    pub fn row(&mut self, row: &Row) -> io::Result<()> {
        let Some(at) = self.columns.index(row.track) else {
            return Ok(());
        };
        let out = &mut self.out;
        match self.format {
            ExportFormat::Csv => {
                write!(out, "{},{}", row.t_ms, row.track.id())?;
                for (i, (_, cols)) in self.columns.tracks.iter().enumerate() {
                    for &c in cols {
                        out.write_all(b",")?;
                        if i == at {
                            value(out, row.values[c], "")?;
                        }
                    }
                }
                out.write_all(b"\n")?;
            }
            ExportFormat::Json => {
                if self.rows > 0 {
                    out.write_all(b",")?;
                }
                write!(out, "\n[{at},{}", row.t_ms)?;
                for &c in &self.columns.tracks[at].1 {
                    out.write_all(b",")?;
                    value(out, row.values[c], "null")?;
                }
                out.write_all(b"]")?;
            }
        }
        self.rows += 1;
        Ok(())
    }

    /// Closes the document; the rows written and the output.
    pub fn finish(mut self) -> io::Result<(u64, W)> {
        if self.format == ExportFormat::Json {
            self.out.write_all(b"\n]}\n")?;
        }
        self.out.flush()?;
        Ok((self.rows, self.out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::catalog::scalar;

    fn rows() -> Vec<Row> {
        let mut scalars = vec![f32::NAN; Track::Scalars.width()];
        scalars[scalar::RTT] = 0.75;
        let mut poses = vec![f32::NAN; Track::Poses.width()];
        poses[Track::Poses.column("head.yaw").unwrap()] = -12.5;
        vec![
            Row {
                track: Track::Scalars,
                seq: 1,
                t_ms: 1000,
                values: scalars,
            },
            Row {
                track: Track::Poses,
                seq: 2,
                t_ms: 1010,
                values: poses,
            },
        ]
    }

    fn export(format: ExportFormat, wanted: Option<&[String]>) -> (u64, String) {
        let range = Range {
            from_ms: Some(1000),
            to_ms: None,
            exported_ms: 5000,
        };
        let mut w = Writer::start(Vec::new(), format, Columns::select(wanted), &range).unwrap();
        for row in rows() {
            w.row(&row).unwrap();
        }
        let (count, bytes) = w.finish().unwrap();
        (count, String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn csv_has_a_column_per_series_and_fills_its_own_tracks() {
        let wanted = [
            "link.rtt_ms".to_owned(),
            "head.yaw".to_owned(),
            "nope".to_owned(),
        ];
        let (count, text) = export(ExportFormat::Csv, Some(&wanted));
        assert_eq!(count, 2);
        assert_eq!(
            text,
            "t_ms,track,link.rtt_ms,head.yaw\n1000,scalars,0.75,\n1010,poses,,-12.5\n"
        );
        let (_, all) = export(ExportFormat::Csv, None);
        let header = all.lines().next().unwrap();
        assert_eq!(
            header.split(',').count(),
            2 + catalog::infos().len(),
            "every series"
        );
    }

    #[test]
    fn json_is_one_document_with_the_catalog_and_rows() {
        let wanted = ["link.rtt_ms".to_owned(), "head.yaw".to_owned()];
        let (_, text) = export(ExportFormat::Json, Some(&wanted));
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["format"], "openloop-telemetry");
        assert_eq!(doc["from_ms"], 1000);
        assert!(doc["to_ms"].is_null());
        assert_eq!(doc["series"].as_array().unwrap().len(), 2);
        assert_eq!(doc["series"][1]["unit"], "deg");
        assert_eq!(doc["tracks"][1]["columns"][0], "head.yaw");
        assert_eq!(doc["rows"][0], json!([0, 1000, 0.75]));
        assert_eq!(doc["rows"][1], json!([1, 1010, -12.5]));
        let (_, all) = export(ExportFormat::Json, None);
        let doc: serde_json::Value = serde_json::from_str(&all).unwrap();
        assert!(doc["rows"][0][2].is_null(), "NaN is null");
        let (_, none) = export(ExportFormat::Json, Some(&[]));
        let doc: serde_json::Value = serde_json::from_str(&none).unwrap();
        assert_eq!(doc["rows"], json!([]));
    }
}
