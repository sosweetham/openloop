//! What a media file holds, as `ffprobe` reports it, and which of its streams a playback uses
//! (docs/ARCHITECTURE.md § Media).

use std::os::fd::OwnedFd;
use std::time::Duration;

use serde_json::Value;

use super::tools::{Tools, run};

const LIMIT: Duration = Duration::from_secs(20);
/// The most `ffprobe` may say about one file; a few hundred streams and chapters fit.
const MAX_REPORT: usize = 16 << 20;
/// Subtitles that are text, which `ffmpeg` converts to SubRip and the headset draws itself;
/// pictures of text are not shown.
const TEXT_SUBTITLES: &[&str] = &[
    "subrip",
    "srt",
    "ass",
    "ssa",
    "mov_text",
    "webvtt",
    "text",
    "microdvd",
    "sami",
    "mpl2",
    "jacosub",
    "realtext",
    "subviewer",
    "subviewer1",
    "vplayer",
    "pjs",
    "stl",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub duration_us: i64,
    /// Where the file's timestamps start; positions count from here.
    pub start_us: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub video: Option<VideoStream>,
    pub audio: Option<usize>,
    pub subtitle: Option<usize>,
    /// The stream holding an attached picture, such as a song's album art.
    pub cover: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoStream {
    pub index: usize,
    pub codec: String,
    pub profile: String,
    pub pix_fmt: String,
    pub width: u32,
    pub height: u32,
    pub interlaced: bool,
    /// Its transfer characteristic, as `ffprobe` names it; empty when the file does not say.
    pub transfer: String,
}

impl VideoStream {
    /// High dynamic range (PQ or HLG): the headset would show its code values as SDR, washed out
    /// and dim, so it is tone-mapped where that can be done.
    pub fn hdr(&self) -> bool {
        matches!(self.transfer.as_str(), "smpte2084" | "arib-std-b67")
    }

    /// The headset decodes it as it is: progressive 8-bit H.264 up to 4K, or progressive 8- or
    /// 10-bit 4:2:0 HEVC up to 8K. Anything else is converted to H.264 first.
    pub fn decodable(&self) -> bool {
        let fits = |side| self.width <= side && self.height <= side;
        let main = matches!(self.pix_fmt.as_str(), "yuv420p" | "yuvj420p");
        !self.interlaced
            && match self.codec.as_str() {
                "h264" => {
                    main && fits(4096)
                        && matches!(
                            self.profile.as_str(),
                            "Baseline" | "Constrained Baseline" | "Main" | "High"
                        )
                }
                "hevc" => {
                    (main || self.pix_fmt == "yuv420p10le")
                        && fits(8192)
                        && matches!(self.profile.as_str(), "Main" | "Main 10")
                }
                _ => false,
            }
    }
}

pub fn probe(tools: &Tools, file: OwnedFd) -> Result<Probe, String> {
    let mut command = tools.ffprobe();
    command.args([
        "-protocol_whitelist",
        "fd",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "-i",
        "fd:",
    ]);
    let json = run(command, Some(file), MAX_REPORT, LIMIT)?;
    parse(&String::from_utf8_lossy(&json))
}

pub fn parse(json: &str) -> Result<Probe, String> {
    let root: Value = serde_json::from_str(json).map_err(|e| format!("ffprobe: {e}"))?;
    let format = &root["format"];
    let seconds = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .map_or(0, |s| (s * 1e6) as i64)
    };
    let mut probe = Probe {
        duration_us: seconds(&format["duration"]),
        start_us: seconds(&format["start_time"]),
        ..Probe::default()
    };
    let empty = Vec::new();
    let streams = root["streams"].as_array().unwrap_or(&empty);
    let flag = |s: &Value, name: &str| s["disposition"][name].as_i64() == Some(1);
    let index = |s: &Value| s["index"].as_u64().map(|i| i as usize);
    let of_type = |kind: &'static str| {
        streams
            .iter()
            .filter(move |s| s["codec_type"].as_str() == Some(kind))
    };
    probe.cover = of_type("video")
        .find(|s| flag(s, "attached_pic"))
        .and_then(index);
    let videos: Vec<&Value> = of_type("video")
        .filter(|s| !flag(s, "attached_pic"))
        .collect();
    let video = videos
        .iter()
        .find(|s| flag(s, "default"))
        .or_else(|| videos.first());
    probe.video = video.and_then(|s| {
        Some(VideoStream {
            index: index(s)?,
            codec: text(&s["codec_name"]),
            profile: text(&s["profile"]),
            pix_fmt: text(&s["pix_fmt"]),
            width: s["width"].as_u64()? as u32,
            height: s["height"].as_u64()? as u32,
            interlaced: !matches!(
                s["field_order"].as_str(),
                None | Some("progressive") | Some("unknown")
            ),
            transfer: text(&s["color_transfer"]),
        })
    });
    let audio: Vec<&Value> = of_type("audio").collect();
    let chosen_audio = audio
        .iter()
        .find(|s| flag(s, "default"))
        .or_else(|| audio.first());
    probe.audio = chosen_audio.and_then(|s| index(s));
    // Subtitles show only where the file asks for them, as players do.
    probe.subtitle = of_type("subtitle")
        .filter(|s| TEXT_SUBTITLES.contains(&s["codec_name"].as_str().unwrap_or("")))
        .find(|s| flag(s, "forced") || flag(s, "default"))
        .and_then(index);
    // Tags live on the container, or on the audio stream for Ogg.
    let tag = |name: &str| {
        [
            &format["tags"],
            chosen_audio.map_or(&Value::Null, |s| &s["tags"]),
        ]
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|tags| tags.iter())
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| text(v))
        .unwrap_or_default()
    };
    probe.title = tag("title");
    probe.artist = tag("artist");
    if probe.artist.is_empty() {
        probe.artist = tag("album_artist");
    }
    probe.album = tag("album");
    Ok(probe)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILM: &str = r#"{
        "streams": [
            {"index": 0, "codec_name": "hevc", "codec_type": "video", "profile": "Main 10",
             "pix_fmt": "yuv420p10le", "width": 3840, "height": 1608, "field_order": "progressive",
             "color_transfer": "smpte2084",
             "disposition": {"default": 1, "attached_pic": 0}},
            {"index": 1, "codec_name": "eac3", "codec_type": "audio", "channels": 6,
             "disposition": {"default": 0}, "tags": {"language": "jpn"}},
            {"index": 2, "codec_name": "aac", "codec_type": "audio", "channels": 2,
             "disposition": {"default": 1}},
            {"index": 3, "codec_name": "hdmv_pgs_subtitle", "codec_type": "subtitle",
             "disposition": {"default": 1}},
            {"index": 4, "codec_name": "ass", "codec_type": "subtitle",
             "disposition": {"default": 1}},
            {"index": 5, "codec_name": "mjpeg", "codec_type": "video", "width": 600, "height": 900,
             "disposition": {"default": 0, "attached_pic": 1}}
        ],
        "format": {"start_time": "0.042000", "duration": "7212.512000",
                   "tags": {"title": "A Film"}}
    }"#;

    #[test]
    fn a_film_plays_its_default_streams_and_text_subtitles() {
        let probe = parse(FILM).unwrap();
        assert_eq!(probe.duration_us, 7_212_512_000);
        assert_eq!(probe.start_us, 42_000);
        assert_eq!(probe.title, "A Film");
        let video = probe.video.as_ref().unwrap();
        assert_eq!((video.index, video.width, video.height), (0, 3840, 1608));
        assert!(video.decodable());
        assert!(video.hdr(), "{}", video.transfer);
        assert_eq!(probe.audio, Some(2));
        assert_eq!(probe.subtitle, Some(4), "the picture subtitles are skipped");
        assert_eq!(probe.cover, Some(5));
    }

    #[test]
    fn every_text_subtitle_ffmpeg_reads_is_shown() {
        for codec in ["microdvd", "sami", "subrip"] {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_name": "{codec}", "codec_type": "subtitle",
                                  "disposition": {{"default": 1}}}}], "format": {{}}}}"#
            );
            assert_eq!(parse(&json).unwrap().subtitle, Some(0), "{codec}");
        }
    }

    #[test]
    fn a_song_takes_its_tags_from_the_stream_when_the_file_has_none() {
        let song = r#"{
            "streams": [{"index": 0, "codec_name": "vorbis", "codec_type": "audio",
                         "disposition": {"default": 1},
                         "tags": {"TITLE": "Song", "ARTIST": "Band", "ALBUM": "Record"}}],
            "format": {"duration": "200.5"}
        }"#;
        let probe = parse(song).unwrap();
        assert_eq!(
            (
                probe.title.as_str(),
                probe.artist.as_str(),
                probe.album.as_str()
            ),
            ("Song", "Band", "Record")
        );
        assert_eq!((probe.audio, probe.video.as_ref()), (Some(0), None));
    }

    #[test]
    fn only_what_the_headset_decodes_goes_as_it_is() {
        let stream = |codec: &str, profile: &str, pix: &str, interlaced| VideoStream {
            codec: codec.into(),
            profile: profile.into(),
            pix_fmt: pix.into(),
            width: 1920,
            height: 1080,
            interlaced,
            ..VideoStream::default()
        };
        assert!(stream("h264", "High", "yuv420p", false).decodable());
        assert!(!stream("h264", "High 10", "yuv420p10le", false).decodable());
        assert!(!stream("h264", "High", "yuv420p", true).decodable());
        assert!(stream("hevc", "Main 10", "yuv420p10le", false).decodable());
        assert!(!stream("hevc", "Rext", "yuv444p", false).decodable());
        assert!(!stream("mpeg4", "Simple Profile", "yuv420p", false).decodable());
    }
}
