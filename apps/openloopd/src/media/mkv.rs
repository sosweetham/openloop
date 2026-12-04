//! Reads the Matroska stream `ffmpeg` writes for a playback (docs/ARCHITECTURE.md § Media) as it
//! arrives on a pipe: its tracks, then its blocks in the order they come. Only what a playback
//! uses is read; everything else is skipped. RFC 9559 is the format of record.

use std::io::{self, Read};

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const VIDEO: u32 = 0xE0;
const PIXEL_WIDTH: u32 = 0xB0;
const PIXEL_HEIGHT: u32 = 0xBA;
const AUDIO: u32 = 0xE1;
const SAMPLING_FREQUENCY: u32 = 0xB5;
const CHANNELS: u32 = 0x9F;
const CLUSTER: u32 = 0x1F43_B675;
const CLUSTER_TIMESTAMP: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const BLOCK_DURATION: u32 = 0x9B;
const REFERENCE_BLOCK: u32 = 0xFB;
/// The children of a segment; one of them ends a cluster of unknown size.
const LEVEL_1: [u32; 9] = [
    0x114D_9B74, // SeekHead
    INFO,
    TRACKS,
    CLUSTER,
    0x1C53_BB6B, // Cues
    0x1941_A469, // Attachments
    0x1043_A770, // Chapters
    0x1254_C367, // Tags
    EBML,
];
/// No element a playback reads is larger; a bigger one is a broken stream.
const MAX_ELEMENT: u64 = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub number: u64,
    pub kind: TrackKind,
    pub codec: String,
    pub private: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub sample_rate: f64,
    pub channels: u32,
}

impl Default for Track {
    fn default() -> Self {
        Track {
            number: 0,
            kind: TrackKind::Other,
            codec: String::new(),
            private: Vec::new(),
            width: 0,
            height: 0,
            sample_rate: 8000.0,
            channels: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub track: u64,
    pub pts_ns: i64,
    pub keyframe: bool,
    pub duration_ns: Option<i64>,
    /// One frame, or several when the block is laced.
    pub frames: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Once, before the first block.
    Tracks(Vec<Track>),
    Block(Block),
}

/// An open master element: its id and where it ends, `None` for an unknown size.
struct Open {
    id: u32,
    end: Option<u64>,
}

#[derive(Default)]
struct Group {
    block: Option<Vec<u8>>,
    duration: Option<u64>,
    referenced: bool,
}

pub struct Reader<R> {
    input: R,
    at: u64,
    open: Vec<Open>,
    scale_ns: u64,
    cluster_ts: i64,
    tracks: Vec<Track>,
    track: Option<Track>,
    group: Option<Group>,
    /// Read past its header, waiting to be returned.
    pending: Option<(u32, Option<u64>)>,
}

impl<R: Read> Reader<R> {
    pub fn new(input: R) -> Self {
        Reader {
            input,
            at: 0,
            open: Vec::new(),
            scale_ns: 1_000_000,
            cluster_ts: 0,
            tracks: Vec::new(),
            track: None,
            group: None,
            pending: None,
        }
    }

    /// The next tracks or block; `Ok(None)` at the end of the stream.
    pub fn next(&mut self) -> io::Result<Option<Item>> {
        loop {
            if let Some(item) = self.close_ended()? {
                return Ok(Some(item));
            }
            let Some((id, size)) = self.header()? else {
                // The end of the stream closes everything still open.
                while let Some(open) = self.open.pop() {
                    if let Some(item) = self.closed(open.id)? {
                        return Ok(Some(item));
                    }
                }
                return Ok(None);
            };
            // A level-1 element ends any cluster of unknown size it follows.
            if LEVEL_1.contains(&id)
                && let Some(top) = self.open.last()
                && top.id == CLUSTER
                && top.end.is_none()
            {
                self.pending = Some((id, size));
                self.open.pop();
                continue;
            }
            match id {
                SEGMENT | INFO | TRACKS | TRACK_ENTRY | VIDEO | AUDIO | CLUSTER | BLOCK_GROUP => {
                    let end = size.map(|s| self.at + s);
                    self.open.push(Open { id, end });
                    match id {
                        TRACK_ENTRY => self.track = Some(Track::default()),
                        BLOCK_GROUP => self.group = Some(Group::default()),
                        _ => {}
                    }
                }
                _ => {
                    let size = size.ok_or_else(|| broken("a leaf of unknown size"))?;
                    if let Some(item) = self.leaf(id, size)? {
                        return Ok(Some(item));
                    }
                }
            }
        }
    }

    /// Closes the masters that end where the stream is now.
    fn close_ended(&mut self) -> io::Result<Option<Item>> {
        while let Some(top) = self.open.last() {
            if top.end.is_none_or(|end| end > self.at) {
                break;
            }
            let id = top.id;
            self.open.pop();
            if let Some(item) = self.closed(id)? {
                return Ok(Some(item));
            }
        }
        Ok(None)
    }

    fn closed(&mut self, id: u32) -> io::Result<Option<Item>> {
        match id {
            TRACK_ENTRY => {
                if let Some(track) = self.track.take() {
                    self.tracks.push(track);
                }
                Ok(None)
            }
            TRACKS => Ok(Some(Item::Tracks(self.tracks.clone()))),
            BLOCK_GROUP => {
                let Some(group) = self.group.take() else {
                    return Ok(None);
                };
                let Some(bytes) = group.block else {
                    return Ok(None);
                };
                let mut block = self.block(&bytes, false)?;
                block.keyframe = !group.referenced;
                block.duration_ns = group
                    .duration
                    .map(|d| (d.saturating_mul(self.scale_ns)) as i64);
                Ok(Some(Item::Block(block)))
            }
            _ => Ok(None),
        }
    }

    fn leaf(&mut self, id: u32, size: u64) -> io::Result<Option<Item>> {
        if size > MAX_ELEMENT {
            return Err(broken("an element larger than any playback sends"));
        }
        let wanted = matches!(
            id,
            TIMESTAMP_SCALE
                | TRACK_NUMBER
                | TRACK_TYPE
                | CODEC_ID
                | CODEC_PRIVATE
                | PIXEL_WIDTH
                | PIXEL_HEIGHT
                | SAMPLING_FREQUENCY
                | CHANNELS
                | CLUSTER_TIMESTAMP
                | SIMPLE_BLOCK
                | BLOCK
                | BLOCK_DURATION
                | REFERENCE_BLOCK
        );
        if !wanted {
            self.skip(size)?;
            return Ok(None);
        }
        let bytes = self.bytes(size as usize)?;
        let uint = || bytes.iter().fold(0u64, |v, &b| v << 8 | u64::from(b));
        match id {
            TIMESTAMP_SCALE => self.scale_ns = uint().max(1),
            CLUSTER_TIMESTAMP => self.cluster_ts = uint() as i64,
            SIMPLE_BLOCK => return self.block(&bytes, true).map(|b| Some(Item::Block(b))),
            BLOCK => {
                if let Some(group) = &mut self.group {
                    group.block = Some(bytes);
                }
            }
            BLOCK_DURATION => {
                if let Some(group) = &mut self.group {
                    group.duration = Some(uint());
                }
            }
            REFERENCE_BLOCK => {
                if let Some(group) = &mut self.group {
                    group.referenced = true;
                }
            }
            _ => {
                if let Some(track) = &mut self.track {
                    match id {
                        TRACK_NUMBER => track.number = uint(),
                        TRACK_TYPE => {
                            track.kind = match uint() {
                                1 => TrackKind::Video,
                                2 => TrackKind::Audio,
                                0x11 => TrackKind::Subtitle,
                                _ => TrackKind::Other,
                            }
                        }
                        CODEC_ID => {
                            track.codec = String::from_utf8_lossy(&bytes)
                                .trim_end_matches('\0')
                                .to_owned();
                        }
                        CODEC_PRIVATE => track.private = bytes,
                        PIXEL_WIDTH => track.width = uint() as u32,
                        PIXEL_HEIGHT => track.height = uint() as u32,
                        SAMPLING_FREQUENCY => track.sample_rate = float(&bytes)?,
                        CHANNELS => track.channels = uint() as u32,
                        _ => {}
                    }
                }
            }
        }
        Ok(None)
    }

    /// A SimpleBlock's or Block's payload: track, timestamp, flags and its frames.
    fn block(&self, bytes: &[u8], simple: bool) -> io::Result<Block> {
        let (track, used) = vint(bytes, false).ok_or_else(|| broken("a block's track"))?;
        let rest = &bytes[used..];
        if rest.len() < 3 {
            return Err(broken("a block's header"));
        }
        let relative = i64::from(i16::from_be_bytes([rest[0], rest[1]]));
        let flags = rest[2];
        let payload = &rest[3..];
        let frames = match (flags >> 1) & 3 {
            0 => vec![payload.to_vec()],
            lacing => unlace(payload, lacing)?,
        };
        let ticks = self.cluster_ts.saturating_add(relative);
        Ok(Block {
            track: track.ok_or_else(|| broken("a block's track"))?,
            pts_ns: ticks.saturating_mul(self.scale_ns as i64),
            keyframe: simple && flags & 0x80 != 0,
            duration_ns: None,
            frames,
        })
    }

    /// The next element's id and size, `None` for an unknown size; `Ok(None)` at the end.
    fn header(&mut self) -> io::Result<Option<(u32, Option<u64>)>> {
        if let Some(pending) = self.pending.take() {
            return Ok(Some(pending));
        }
        let mut first = [0u8; 1];
        if self.read_some(&mut first)? == 0 {
            return Ok(None);
        }
        let id_len = first[0].leading_zeros() as usize + 1;
        if id_len > 4 {
            return Err(broken("an element id"));
        }
        let mut id = u32::from(first[0]);
        for _ in 1..id_len {
            id = id << 8 | u32::from(self.byte()?);
        }
        let lead = self.byte()?;
        let size_len = lead.leading_zeros() as usize + 1;
        if size_len > 8 {
            return Err(broken("an element size"));
        }
        let mut raw = [0u8; 8];
        raw[0] = lead;
        self.fill(&mut raw[1..size_len])?;
        let (size, _) = vint(&raw[..size_len], true).ok_or_else(|| broken("an element size"))?;
        if let Some(open) = self.open.last()
            && let (Some(end), Some(size)) = (open.end, size)
            && self.at + size > end
        {
            return Err(broken("an element larger than its parent"));
        }
        Ok(Some((id, size)))
    }

    fn byte(&mut self) -> io::Result<u8> {
        let mut b = [0u8; 1];
        self.fill(&mut b)?;
        Ok(b[0])
    }

    fn bytes(&mut self, n: usize) -> io::Result<Vec<u8>> {
        let mut v = vec![0u8; n];
        self.fill(&mut v)?;
        Ok(v)
    }

    fn skip(&mut self, mut n: u64) -> io::Result<()> {
        let mut sink = [0u8; 16 << 10];
        while n > 0 {
            let chunk = n.min(sink.len() as u64) as usize;
            self.fill(&mut sink[..chunk])?;
            n -= chunk as u64;
        }
        Ok(())
    }

    fn fill(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.input.read_exact(buf)?;
        self.at += buf.len() as u64;
        Ok(())
    }

    fn read_some(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.input.read(buf) {
                Ok(n) => {
                    self.at += n as u64;
                    return Ok(n);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

fn broken(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("Matroska: {what}"))
}

/// A variable-length integer and the bytes it took. A size keeps its marker bit out and reads
/// all ones as unknown, `None`.
fn vint(bytes: &[u8], size: bool) -> Option<(Option<u64>, usize)> {
    let first = *bytes.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || bytes.len() < len {
        return None;
    }
    let mut value = u64::from(first) & (0xff >> len);
    for &b in &bytes[1..len] {
        value = value << 8 | u64::from(b);
    }
    let unknown = size && value == (1u64 << (7 * len)) - 1;
    Some((if unknown { None } else { Some(value) }, len))
}

fn float(bytes: &[u8]) -> io::Result<f64> {
    match bytes.len() {
        4 => Ok(f64::from(f32::from_be_bytes(bytes.try_into().expect("4")))),
        8 => Ok(f64::from_be_bytes(bytes.try_into().expect("8"))),
        0 => Ok(0.0),
        _ => Err(broken("a float")),
    }
}

/// Splits a laced payload (1 Xiph, 2 fixed-size, 3 EBML) into its frames.
fn unlace(payload: &[u8], lacing: u8) -> io::Result<Vec<Vec<u8>>> {
    let count = usize::from(*payload.first().ok_or_else(|| broken("a lace"))?) + 1;
    let mut at = 1;
    let mut sizes = Vec::with_capacity(count);
    match lacing {
        1 => {
            for _ in 1..count {
                let mut size = 0usize;
                loop {
                    let b = *payload.get(at).ok_or_else(|| broken("a Xiph lace"))?;
                    at += 1;
                    size += usize::from(b);
                    if b != 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        2 => {
            let each = (payload.len() - 1) / count;
            if each * count != payload.len() - 1 {
                return Err(broken("a fixed lace"));
            }
            sizes.resize(count - 1, each);
        }
        _ => {
            let (first, used) =
                vint(&payload[at..], false).ok_or_else(|| broken("an EBML lace"))?;
            at += used;
            let mut size = first.ok_or_else(|| broken("an EBML lace"))? as i64;
            sizes.push(size as usize);
            for _ in 2..count {
                let (raw, used) =
                    vint(&payload[at..], false).ok_or_else(|| broken("an EBML lace"))?;
                at += used;
                let raw = raw.ok_or_else(|| broken("an EBML lace"))? as i64;
                let bias = (1i64 << (7 * used - 1)) - 1;
                size += raw - bias;
                if size < 0 {
                    return Err(broken("an EBML lace"));
                }
                sizes.push(size as usize);
            }
        }
    }
    let known: usize = sizes.iter().sum();
    let last = payload
        .len()
        .checked_sub(at + known)
        .ok_or_else(|| broken("a lace longer than its block"))?;
    sizes.push(last);
    let mut frames = Vec::with_capacity(count);
    for size in sizes {
        frames.push(payload[at..at + size].to_vec());
        at += size;
    }
    Ok(frames)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds Matroska elements by hand.
    pub(crate) fn element(id: u32, body: &[u8]) -> Vec<u8> {
        let mut out = id_bytes(id);
        out.extend_from_slice(&size_bytes(Some(body.len() as u64)));
        out.extend_from_slice(body);
        out
    }

    pub(crate) fn unknown_size(id: u32, body: &[u8]) -> Vec<u8> {
        let mut out = id_bytes(id);
        out.push(0x01);
        out.extend_from_slice(&[0xff; 7]);
        out.extend_from_slice(body);
        out
    }

    fn id_bytes(id: u32) -> Vec<u8> {
        let bytes = id.to_be_bytes();
        let skip = bytes.iter().take_while(|&&b| b == 0).count();
        bytes[skip..].to_vec()
    }

    fn size_bytes(size: Option<u64>) -> Vec<u8> {
        match size {
            None => vec![0xff],
            Some(s) => {
                let mut v = (s | 1 << 56).to_be_bytes().to_vec();
                v[0] = 0x01;
                v
            }
        }
    }

    pub(crate) fn uint(id: u32, v: u64) -> Vec<u8> {
        element(id, &v.to_be_bytes())
    }

    pub(crate) fn simple_block(track: u8, relative: i16, keyframe: bool, data: &[u8]) -> Vec<u8> {
        let mut body = vec![0x80 | track];
        body.extend_from_slice(&relative.to_be_bytes());
        body.push(if keyframe { 0x80 } else { 0 });
        body.extend_from_slice(data);
        element(SIMPLE_BLOCK, &body)
    }

    pub(crate) fn track(number: u8, kind: u64, codec: &str, extra: &[u8]) -> Vec<u8> {
        let mut body = uint(TRACK_NUMBER, u64::from(number));
        body.extend(uint(TRACK_TYPE, kind));
        body.extend(element(CODEC_ID, codec.as_bytes()));
        body.extend_from_slice(extra);
        element(TRACK_ENTRY, &body)
    }

    fn stream(clusters: &[Vec<u8>], unknown_clusters: bool) -> Vec<u8> {
        let mut segment = element(INFO, &uint(TIMESTAMP_SCALE, 1_000_000));
        let mut video = uint(PIXEL_WIDTH, 1280);
        video.extend(uint(PIXEL_HEIGHT, 720));
        let mut audio = element(SAMPLING_FREQUENCY, &48_000f64.to_be_bytes());
        audio.extend(uint(CHANNELS, 2));
        let mut tracks = track(1, 1, "V_MPEGH/ISO/HEVC", &element(VIDEO, &video));
        tracks.extend(track(2, 2, "A_PCM/INT/LIT", &element(AUDIO, &audio)));
        tracks.extend(track(3, 0x11, "S_TEXT/UTF8", &[]));
        segment.extend(element(TRACKS, &tracks));
        segment.extend(element(0xEC, &[0; 5])); // Void
        for cluster in clusters {
            segment.extend(if unknown_clusters {
                unknown_size(CLUSTER, cluster)
            } else {
                element(CLUSTER, cluster)
            });
        }
        let mut out = element(EBML, &element(0x4282, b"matroska"));
        out.extend(unknown_size(SEGMENT, &segment));
        out
    }

    fn read_all(bytes: &[u8]) -> Vec<Item> {
        let mut reader = Reader::new(bytes);
        let mut items = Vec::new();
        while let Some(item) = reader.next().unwrap() {
            items.push(item);
        }
        items
    }

    fn clusters() -> Vec<Vec<u8>> {
        let mut first = uint(CLUSTER_TIMESTAMP, 4004);
        first.extend(simple_block(1, 0, true, b"key"));
        first.extend(simple_block(1, -42, false, b"rasl"));
        first.extend(simple_block(2, 996, true, &[1, 0, 255, 255]));
        let mut group = element(BLOCK, &{
            let mut b = vec![0x83, 0x05, 0xD8, 0x00];
            b.extend_from_slice(b"Hello");
            b
        });
        group.extend(uint(BLOCK_DURATION, 1500));
        first.extend(element(BLOCK_GROUP, &group));
        let mut second = uint(CLUSTER_TIMESTAMP, 6000);
        second.extend(simple_block(1, 5, false, b"p"));
        vec![first, second]
    }

    #[test]
    fn tracks_then_blocks_with_their_times() {
        for unknown in [false, true] {
            let items = read_all(&stream(&clusters(), unknown));
            let Item::Tracks(tracks) = &items[0] else {
                panic!("tracks first: {items:?}");
            };
            assert_eq!(tracks.len(), 3);
            assert_eq!(
                (
                    tracks[0].kind,
                    tracks[0].codec.as_str(),
                    tracks[0].width,
                    tracks[0].height
                ),
                (TrackKind::Video, "V_MPEGH/ISO/HEVC", 1280, 720)
            );
            assert_eq!(
                (tracks[1].kind, tracks[1].sample_rate, tracks[1].channels),
                (TrackKind::Audio, 48_000.0, 2)
            );
            assert_eq!(tracks[2].kind, TrackKind::Subtitle);
            let blocks: Vec<&Block> = items[1..]
                .iter()
                .map(|i| match i {
                    Item::Block(b) => b,
                    other => panic!("{other:?}"),
                })
                .collect();
            let summary: Vec<(u64, i64, bool)> = blocks
                .iter()
                .map(|b| (b.track, b.pts_ns / 1_000_000, b.keyframe))
                .collect();
            assert_eq!(
                summary,
                [
                    (1, 4004, true),
                    (1, 3962, false),
                    (2, 5000, true),
                    (3, 5500, true),
                    (1, 6005, false)
                ],
                "unknown cluster sizes: {unknown}"
            );
            assert_eq!(blocks[3].frames, [b"Hello".to_vec()]);
            assert_eq!(blocks[3].duration_ns, Some(1_500_000_000));
        }
    }

    #[test]
    fn laced_frames_split_back_into_frames() {
        let frames: [&[u8]; 3] = [b"aaaa", b"bb", b"cccccc"];
        // Xiph: count-1, then sizes of all but the last.
        let mut xiph = vec![2, 4, 2];
        frames.iter().for_each(|f| xiph.extend_from_slice(f));
        assert_eq!(unlace(&xiph, 1).unwrap(), frames);
        // EBML: the first size as a vint, then signed differences.
        let mut ebml = vec![2, 0x84, (0x80 | (63 - 2)) as u8];
        frames.iter().for_each(|f| ebml.extend_from_slice(f));
        assert_eq!(unlace(&ebml, 3).unwrap(), frames);
        let fixed = [&[2u8][..], b"abcdef"].concat();
        assert_eq!(
            unlace(&fixed, 2).unwrap(),
            [b"ab".to_vec(), b"cd".to_vec(), b"ef".to_vec()]
        );
        assert!(unlace(&[2, 200, 200, 1], 1).is_err());
    }

    #[test]
    fn a_stream_cut_mid_element_is_an_error_not_a_hang() {
        let bytes = stream(&clusters(), false);
        let mut reader = Reader::new(&bytes[..bytes.len() - 3]);
        let mut result = Ok(Some(Item::Tracks(vec![])));
        while let Ok(Some(_)) = result {
            result = reader.next();
        }
        assert!(result.is_err(), "{result:?}");
    }

    #[test]
    fn sizes_and_ids_read_as_the_spec_writes_them() {
        assert_eq!(vint(&[0x81], true), Some((Some(1), 1)));
        assert_eq!(vint(&[0x40, 0x02], true), Some((Some(2), 2)));
        assert_eq!(vint(&[0xff], true), Some((None, 1)));
        assert_eq!(
            vint(&[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], true),
            Some((None, 8))
        );
        assert_eq!(vint(&[0xff], false), Some((Some(127), 1)));
        assert_eq!(vint(&[0x00], true), None);
    }
}
