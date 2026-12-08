//! What the wearer chose for media and is kept between runs in the app's own storage: when to
//! show subtitles, how to mix the sound down, each movie's tracks (`media-choices`), and the
//! stream's quality (`media-quality`). Free of Android, so its tests run on the host.

use std::collections::VecDeque;

use openloop_protocol::{
    AudioMix, Resolution, StreamQuality, SubtitlePolicy, TrackKey, TrackMemory,
};

pub const CHOICES_FILE: &str = "media-choices";
pub const QUALITY_FILE: &str = "media-quality";
/// Movies whose tracks are kept, the least recently chosen forgotten first.
const MAX_FILES: usize = 500;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub policy: SubtitlePolicy,
    pub mix: AudioMix,
    /// By path, the most recently chosen last.
    files: VecDeque<(String, TrackMemory)>,
}

impl Choices {
    /// Reads what [`Choices::text`] wrote; lines it cannot read are skipped.
    pub fn parse(text: &str) -> Self {
        let mut choices = Self::default();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["policy", code] => {
                    if let Ok(code) = code.parse() {
                        choices.policy = SubtitlePolicy::from_code(code);
                    }
                }
                ["mix", code] => {
                    if let Ok(code) = code.parse() {
                        choices.mix = AudioMix::from_code(code);
                    }
                }
                ["file", path, rest @ ..] if rest.len() == 9 => {
                    let key = |f: &[&str]| -> Option<TrackKey> {
                        Some(TrackKey {
                            id: f[0].parse().ok()?,
                            codec: f[1].into(),
                            language: f[2].into(),
                            title: f[3].into(),
                        })
                    };
                    if let (Some(audio), Some(subtitle)) = (key(&rest[0..4]), key(&rest[4..8])) {
                        let memory = TrackMemory {
                            audio,
                            subtitle,
                            forced_only: rest[8] == "1",
                        };
                        choices.remember((*path).to_owned(), memory);
                    }
                }
                _ => {}
            }
        }
        choices
    }

    pub fn text(&self) -> String {
        let mut text = format!("policy\t{}\nmix\t{}\n", self.policy.code(), self.mix.code());
        for (path, memory) in &self.files {
            let mut fields = vec!["file".to_owned(), clean(path)];
            for key in [&memory.audio, &memory.subtitle] {
                fields.push(key.id.to_string());
                fields.extend([&key.codec, &key.language, &key.title].map(|f| clean(f)));
            }
            fields.push(if memory.forced_only { "1" } else { "0" }.into());
            text += &fields.join("\t");
            text.push('\n');
        }
        text
    }

    pub fn remembered(&self, path: &str) -> Option<&TrackMemory> {
        self.files.iter().find(|(p, _)| p == path).map(|(_, m)| m)
    }

    pub fn remember(&mut self, path: String, memory: TrackMemory) {
        self.files.retain(|(p, _)| *p != path);
        self.files.push_back((path, memory));
        while self.files.len() > MAX_FILES {
            self.files.pop_front();
        }
    }
}

/// A field without what separates fields and lines.
fn clean(field: &str) -> String {
    field.replace(['\t', '\n', '\r'], " ")
}

pub fn quality_text(quality: &StreamQuality) -> String {
    format!("{}\t{}\n", quality.resolution.code(), quality.max_kbps)
}

pub fn parse_quality(text: &str) -> StreamQuality {
    let mut fields = text.trim().split('\t');
    let resolution = fields
        .next()
        .and_then(|f| f.parse().ok())
        .map_or(Resolution::Auto, Resolution::from_code);
    let max_kbps = fields.next().and_then(|f| f.parse().ok()).unwrap_or(0);
    StreamQuality {
        resolution,
        max_kbps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openloop_protocol::NO_TRACK;

    fn memory(audio: u32, title: &str) -> TrackMemory {
        TrackMemory {
            audio: TrackKey {
                id: audio,
                codec: "truehd".into(),
                language: "eng".into(),
                title: title.into(),
            },
            subtitle: TrackKey {
                id: NO_TRACK,
                ..TrackKey::default()
            },
            forced_only: true,
        }
    }

    #[test]
    fn choices_read_back_as_written() {
        let mut choices = Choices {
            policy: SubtitlePolicy::Always,
            mix: AudioMix::Night,
            ..Choices::default()
        };
        choices.remember("/a/Film.mkv".into(), memory(1, "Atmos\twith a tab"));
        choices.remember("/b/Other.mkv".into(), memory(3, "DDP"));
        let back = Choices::parse(&choices.text());
        assert_eq!(back.policy, SubtitlePolicy::Always);
        assert_eq!(back.mix, AudioMix::Night);
        assert_eq!(
            back.remembered("/a/Film.mkv").unwrap().audio.title,
            "Atmos with a tab"
        );
        assert_eq!(back.remembered("/b/Other.mkv"), Some(&memory(3, "DDP")));
        assert_eq!(
            Choices::parse("nonsense\nfile\tshort\n"),
            Choices::default()
        );
    }

    #[test]
    fn the_least_recently_chosen_is_forgotten_first() {
        let mut choices = Choices::default();
        for n in 0..=MAX_FILES {
            choices.remember(format!("/{n}"), memory(1, ""));
        }
        choices.remember("/1".into(), memory(2, ""));
        choices.remember("/new".into(), memory(1, ""));
        assert!(choices.remembered("/0").is_none() && choices.remembered("/2").is_none());
        assert_eq!(choices.remembered("/1").unwrap().audio.id, 2);
    }

    #[test]
    fn quality_reads_back() {
        let quality = StreamQuality {
            resolution: Resolution::P1080,
            max_kbps: 20_000,
        };
        assert_eq!(parse_quality(&quality_text(&quality)), quality);
        assert_eq!(parse_quality("junk"), StreamQuality::default());
    }
}
