//! What a media file holds, as `ffprobe` reports it, and which of its streams a playback uses
//! (docs/ARCHITECTURE.md § Media).

use std::os::fd::OwnedFd;
use std::time::Duration;

use openloop_protocol::{Mastering, TrackKind, VideoColor};
use serde_json::Value;

use super::tools::{Tools, run};
use super::tracks::{self, TrackInfo};

const LIMIT: Duration = Duration::from_secs(20);
/// The most `ffprobe` may say about one file; a few hundred streams and chapters fit.
const MAX_REPORT: usize = 16 << 20;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub duration_us: i64,
    /// Where the file's timestamps start; positions count from here.
    pub start_us: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub video: Option<VideoStream>,
    /// A song's sound, and a movie's when none is chosen: the default, or the first.
    pub audio: Option<usize>,
    /// The stream holding an attached picture, such as a song's album art.
    pub cover: Option<usize>,
    /// Every sound and subtitle stream, in the file's order.
    pub tracks: Vec<TrackInfo>,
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
    /// As H.273 codes.
    pub color: VideoColor,
    pub mastering: Option<Mastering>,
    /// MaxCLL and MaxFALL, cd/m²; 0 unknown.
    pub cll: (u16, u16),
    /// Its pictures carry ST 2094-40 (HDR10+) dynamic metadata.
    pub hdr10plus: bool,
    /// It carries Dolby Vision: the profile, or 0 when only its RPUs say so.
    pub dovi_profile: Option<u8>,
    /// (num, den); (0, 1) unknown.
    pub frame_rate: (u32, u32),
    /// The file's average rate less what its sound and subtitles say they take; 0 unknown.
    pub kbps: u32,
}

impl VideoStream {
    /// High dynamic range (PQ or HLG): the headset would show its code values as SDR, washed out
    /// and dim, so it is tone-mapped where that can be done.
    pub fn hdr(&self) -> bool {
        matches!(self.transfer.as_str(), "smpte2084" | "arib-std-b67")
    }

    pub fn pq(&self) -> bool {
        self.transfer == "smpte2084"
    }

    pub fn fps(&self) -> f64 {
        match self.frame_rate {
            (_, 0) | (0, _) => 0.0,
            (num, den) => f64::from(num) / f64::from(den),
        }
    }

    /// Fills in what only its first picture tells, from `ffprobe -show_frames` of it: the
    /// mastering display and light levels a Matroska file may not carry, HDR10+ and Dolby
    /// Vision.
    pub fn take_frame(&mut self, frame: &Value) {
        let empty = Vec::new();
        for side in frame["side_data_list"].as_array().unwrap_or(&empty) {
            self.take_side_data(side);
        }
    }

    fn take_side_data(&mut self, side: &Value) {
        let kind = side["side_data_type"].as_str().unwrap_or_default();
        match kind {
            "Mastering display metadata" if self.mastering.is_none() => {
                let unit = |name: &str, per: f64| {
                    let v = ratio(&side[name]).unwrap_or(0.0) / per;
                    v.round().clamp(0.0, f64::from(u32::MAX))
                };
                let xy = |c: &str| {
                    [
                        unit(&format!("{c}_x"), 0.00002) as u16,
                        unit(&format!("{c}_y"), 0.00002) as u16,
                    ]
                };
                self.mastering = Some(Mastering {
                    primaries: [xy("red"), xy("green"), xy("blue"), xy("white_point")],
                    max_luminance: unit("max_luminance", 0.0001) as u32,
                    min_luminance: unit("min_luminance", 0.0001) as u32,
                });
            }
            "Content light level metadata" if self.cll == (0, 0) => {
                let level = |name: &str| side[name].as_u64().map_or(0, |v| v.min(0xffff) as u16);
                self.cll = (level("max_content"), level("max_average"));
            }
            "DOVI configuration record" => {
                self.dovi_profile = Some(side["dv_profile"].as_u64().unwrap_or(0) as u8);
            }
            "Dolby Vision RPU Data" | "Dolby Vision Metadata" => {
                self.dovi_profile.get_or_insert(0);
            }
            kind if kind.contains("SMPTE2094-40") => self.hdr10plus = true,
            _ => {}
        }
    }

    /// Its stream fields say all [`VideoStream::take_frame`] would: no need to look at a picture.
    pub fn needs_frame(&self) -> bool {
        self.hdr() && (self.mastering.is_none() || self.pq())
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
            ..VideoStream::default()
        })
    });
    if let (Some(video), Some(s)) = (probe.video.as_mut(), video) {
        parse_video_color(video, s);
        video.kbps = video_kbps(s, format, streams);
    }
    probe.tracks = parse_tracks(streams);
    let audio: Vec<&Value> = of_type("audio").collect();
    let chosen_audio = audio
        .iter()
        .find(|s| flag(s, "default"))
        .or_else(|| audio.first());
    probe.audio = chosen_audio.and_then(|s| index(s));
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

/// Every sound and subtitle stream as a track the wearer can choose.
fn parse_tracks(streams: &[Value]) -> Vec<TrackInfo> {
    streams.iter().filter_map(tracks::track).collect()
}

impl Probe {
    pub fn audio_tracks(&self) -> Vec<TrackInfo> {
        self.of_kind(TrackKind::Audio)
    }

    pub fn subtitle_tracks(&self) -> Vec<TrackInfo> {
        self.of_kind(TrackKind::Subtitle)
    }

    fn of_kind(&self, kind: TrackKind) -> Vec<TrackInfo> {
        self.tracks
            .iter()
            .filter(|t| t.track.kind == kind)
            .cloned()
            .collect()
    }
}

/// The stream's colour, mastering display, light levels, frame rate and Dolby Vision, as far as
/// its stream fields say.
fn parse_video_color(video: &mut VideoStream, s: &Value) {
    let name = |key: &str| s[key].as_str().unwrap_or_default();
    video.color = VideoColor {
        primaries: h273_primaries(name("color_primaries")),
        transfer: h273_transfer(name("color_transfer")),
        matrix: h273_matrix(name("color_space")),
        full_range: name("color_range") == "pc",
        bit_depth: bit_depth(name("pix_fmt"), s),
    };
    video.frame_rate = [&s["avg_frame_rate"], &s["r_frame_rate"]]
        .into_iter()
        .find_map(|v| {
            let (num, den) = v.as_str()?.split_once('/')?;
            let (num, den) = (num.parse().ok()?, den.parse().ok()?);
            (num > 0 && den > 0).then_some((num, den))
        })
        .unwrap_or((0, 1));
    let empty = Vec::new();
    for side in s["side_data_list"].as_array().unwrap_or(&empty) {
        video.take_side_data(side);
    }
}

/// What the file's video takes: its own rate, or the file's less every other stream's that says.
fn video_kbps(video: &Value, format: &Value, streams: &[Value]) -> u32 {
    let rate = |v: &Value| -> Option<u64> {
        let text = |v: &Value| v.as_str().and_then(|t| t.parse::<u64>().ok());
        text(&v["bit_rate"])
            .or_else(|| text(&v["tags"]["BPS"]))
            .or_else(|| text(&v["tags"]["BPS-eng"]))
    };
    let bps = rate(video).or_else(|| {
        let others: u64 = streams
            .iter()
            .filter(|s| s["index"] != video["index"])
            .filter_map(rate)
            .sum();
        rate(format).map(|all| all.saturating_sub(others))
    });
    bps.map_or(0, |b| (b / 1000).min(u64::from(u32::MAX)) as u32)
}

fn ratio(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let text = v.as_str()?;
    match text.split_once('/') {
        Some((num, den)) => {
            let den: f64 = den.parse().ok()?;
            (den != 0.0).then_some(num.parse::<f64>().ok()? / den)
        }
        None => text.parse().ok(),
    }
}

fn bit_depth(pix_fmt: &str, s: &Value) -> u8 {
    if let Some(bits) = s["bits_per_raw_sample"]
        .as_str()
        .and_then(|b| b.parse::<u8>().ok())
    {
        return bits;
    }
    if pix_fmt.contains("p10") {
        10
    } else if pix_fmt.contains("p12") {
        12
    } else if pix_fmt.is_empty() {
        0
    } else {
        8
    }
}

/// H.273 colour primaries for `ffprobe`'s name; 0 unspecified.
pub fn h273_primaries(name: &str) -> u8 {
    match name {
        "bt709" => 1,
        "bt470m" => 4,
        "bt470bg" => 5,
        "smpte170m" => 6,
        "smpte240m" => 7,
        "film" => 8,
        "bt2020" => 9,
        "smpte428" => 10,
        "smpte431" => 11,
        "smpte432" => 12,
        "jedec-p22" | "ebu3213" => 22,
        _ => 0,
    }
}

/// H.273 transfer characteristics for `ffprobe`'s name; 0 unspecified.
pub fn h273_transfer(name: &str) -> u8 {
    match name {
        "bt709" => 1,
        "gamma22" => 4,
        "gamma28" => 5,
        "smpte170m" => 6,
        "smpte240m" => 7,
        "linear" => 8,
        "iec61966-2-4" => 11,
        "bt1361e" => 12,
        "iec61966-2-1" => 13,
        "bt2020-10" => 14,
        "bt2020-12" => 15,
        "smpte2084" => 16,
        "smpte428" => 17,
        "arib-std-b67" => 18,
        _ => 0,
    }
}

/// H.273 matrix coefficients for `ffprobe`'s name; 0 unspecified.
pub fn h273_matrix(name: &str) -> u8 {
    match name {
        "bt709" => 1,
        "fcc" => 4,
        "bt470bg" => 5,
        "smpte170m" => 6,
        "smpte240m" => 7,
        "ycgco" => 8,
        "bt2020nc" => 9,
        "bt2020c" => 10,
        "smpte2085" => 11,
        "chroma-derived-nc" => 12,
        "chroma-derived-c" => 13,
        "ictcp" => 14,
        _ => 0,
    }
}

/// The side data of the video's first picture, from a second, quick `ffprobe` of `file`.
pub fn probe_frame(tools: &Tools, file: OwnedFd, stream: usize) -> Result<Value, String> {
    let mut command = tools.ffprobe();
    command.args([
        "-protocol_whitelist",
        "fd",
        "-select_streams",
        &stream.to_string(),
        "-read_intervals",
        "%+#1",
        "-show_frames",
        "-show_entries",
        "frame=side_data_list",
        "-print_format",
        "json",
        "-i",
        "fd:",
    ]);
    let json = run(command, Some(file), MAX_REPORT, LIMIT)?;
    let root: Value = serde_json::from_slice(&json).map_err(|e| format!("ffprobe: {e}"))?;
    Ok(root["frames"][0].clone())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::track_flag;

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
        let subtitles = probe.subtitle_tracks();
        assert_eq!(subtitles.len(), 2);
        assert_eq!(
            subtitles[0].track.flags,
            track_flag::BITMAP | track_flag::DEFAULT
        );
        assert_eq!(subtitles[1].track.flags, track_flag::DEFAULT, "text");
        let audio = probe.audio_tracks();
        assert_eq!(
            (audio[0].track.language.as_str(), audio[0].track.channels),
            ("jpn", 6)
        );
        assert_eq!(probe.cover, Some(5));
    }

    /// The fields `ffprobe` gives of the Spider-Verse UHD release's streams and of its first
    /// picture, trimmed to what the plan reads.
    const SPIDER_VERSE: &str = r#"{
        "streams": [
            {"index": 0, "codec_name": "hevc", "profile": "Main 10", "codec_type": "video",
             "width": 3840, "height": 1608, "pix_fmt": "yuv420p10le", "color_range": "tv",
             "color_space": "bt2020nc", "color_transfer": "smpte2084", "color_primaries": "bt2020",
             "field_order": "progressive", "r_frame_rate": "24000/1001",
             "avg_frame_rate": "24000/1001", "disposition": {"default": 1, "attached_pic": 0}},
            {"index": 1, "codec_name": "truehd", "codec_type": "audio", "channels": 8,
             "disposition": {"default": 0}},
            {"index": 2, "codec_name": "ac3", "codec_type": "audio", "channels": 6,
             "bit_rate": "640000", "disposition": {"default": 0}},
            {"index": 3, "codec_name": "eac3", "codec_type": "audio", "channels": 6,
             "bit_rate": "1024000", "disposition": {"default": 0}},
            {"index": 4, "codec_name": "hdmv_pgs_subtitle", "codec_type": "subtitle",
             "disposition": {"default": 0}}
        ],
        "format": {"start_time": "0.000000", "duration": "7010.048000", "bit_rate": "24966476"}
    }"#;

    const SPIDER_VERSE_FRAME: &str = r#"{"side_data_list": [
        {"side_data_type": "H.26[45] User Data Unregistered SEI message"},
        {"side_data_type": "Mastering display metadata",
         "red_x": "34000/50000", "red_y": "16000/50000", "green_x": "13250/50000",
         "green_y": "34500/50000", "blue_x": "7500/50000", "blue_y": "3000/50000",
         "white_point_x": "15635/50000", "white_point_y": "16450/50000",
         "min_luminance": "50/10000", "max_luminance": "40000000/10000"},
        {"side_data_type": "Content light level metadata", "max_content": 9877, "max_average": 934},
        {"side_data_type": "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)", "num_windows": 1,
         "targeted_system_display_maximum_luminance": "400/1", "maxscl": "2956/100000"},
        {"side_data_type": "Dolby Vision RPU Data"},
        {"side_data_type": "Dolby Vision Metadata", "rpu_type": 2}
    ]}"#;

    #[test]
    fn the_spider_verse_film_is_hdr10_plus_with_dolby_vision_rpus() {
        let mut probe = parse(SPIDER_VERSE).unwrap();
        let video = probe.video.as_mut().unwrap();
        assert_eq!(
            video.color,
            VideoColor {
                primaries: 9,
                transfer: 16,
                matrix: 9,
                full_range: false,
                bit_depth: 10,
            }
        );
        assert_eq!(video.frame_rate, (24_000, 1001));
        assert!((video.fps() - 23.976).abs() < 0.001);
        assert_eq!(
            video.kbps,
            24_966 - 640 - 1024,
            "the sound that says its rate"
        );
        assert!(video.needs_frame(), "no mastering display in the stream");
        video.take_frame(&serde_json::from_str(SPIDER_VERSE_FRAME).unwrap());
        assert_eq!(
            video.mastering,
            Some(Mastering {
                primaries: [
                    [34_000, 16_000],
                    [13_250, 34_500],
                    [7_500, 3_000],
                    [15_635, 16_450]
                ],
                max_luminance: 40_000_000,
                min_luminance: 50,
            })
        );
        assert_eq!(video.cll, (9877, 934));
        assert!(video.hdr10plus);
        assert_eq!(video.dovi_profile, Some(0));
    }

    #[test]
    fn a_dolby_vision_record_names_its_profile_and_sdr_needs_no_picture() {
        let json = r#"{"streams": [{"index": 0, "codec_name": "hevc", "codec_type": "video",
            "width": 1920, "height": 1080, "pix_fmt": "yuv420p10le",
            "color_transfer": "smpte2084", "disposition": {"default": 1},
            "side_data_list": [{"side_data_type": "DOVI configuration record", "dv_profile": 5},
                {"side_data_type": "Mastering display metadata", "max_luminance": "10000000/10000",
                 "min_luminance": "1/10000"}]}], "format": {}}"#;
        let probe = parse(json).unwrap();
        let video = probe.video.unwrap();
        assert_eq!(video.dovi_profile, Some(5));
        assert_eq!(video.mastering.unwrap().max_luminance, 10_000_000);
        assert_eq!(video.frame_rate, (0, 1), "unknown");
        let sdr = parse(FILM.replace("smpte2084", "bt709").as_str()).unwrap();
        assert!(!sdr.video.unwrap().needs_frame());
    }

    #[test]
    fn every_text_subtitle_ffmpeg_reads_can_be_chosen() {
        for codec in ["microdvd", "sami", "subrip"] {
            let json = format!(
                r#"{{"streams": [{{"index": 0, "codec_name": "{codec}", "codec_type": "subtitle",
                                  "disposition": {{"default": 1}}}}], "format": {{}}}}"#
            );
            let tracks = parse(&json).unwrap().subtitle_tracks();
            assert_eq!(tracks[0].track.flags, track_flag::DEFAULT, "{codec}");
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
