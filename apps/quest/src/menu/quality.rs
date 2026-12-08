//! The movie's Quality page, from the Playing page's pill: the largest picture the Mac sends,
//! and what it sends now (docs/ARCHITECTURE.md § Media, Quality).

use openloop_protocol::{Resolution, StreamQuality};

use super::{
    BUTTON, CONTENT_TOP, CONTENT_W, GAP, HOVER, MARGIN, MUTED, ON, Target, WHITE, contains,
};
use crate::media::{Intent, Media};
use crate::ui::{Canvas, Rect};

const CHOICES: [(Resolution, &str); 6] = [
    (Resolution::Auto, "Auto"),
    (Resolution::Original, "Original"),
    (Resolution::P2160, "2160p"),
    (Resolution::P1440, "1440p"),
    (Resolution::P1080, "1080p"),
    (Resolution::P720, "720p"),
];
const PILL_H: f32 = 56.0;
const ROW_Y: f32 = CONTENT_TOP + 70.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Hit {
    Resolution(Resolution),
}

pub(super) fn name(resolution: Resolution) -> &'static str {
    CHOICES
        .iter()
        .find(|(r, _)| *r == resolution)
        .map_or("Auto", |(_, name)| name)
}

fn rect(index: usize) -> Rect {
    let w = (CONTENT_W - GAP * (CHOICES.len() - 1) as f32) / CHOICES.len() as f32;
    (MARGIN + index as f32 * (w + GAP), ROW_Y, w, PILL_H)
}

pub(super) fn target_at(at: (f32, f32)) -> Option<Target> {
    CHOICES
        .iter()
        .enumerate()
        .find(|(i, _)| contains(rect(*i), at))
        .map(|(_, (resolution, _))| Target::Quality(Hit::Resolution(*resolution)))
}

pub(super) fn intent(hit: Hit, media: &Media) -> Option<Intent> {
    let Hit::Resolution(resolution) = hit;
    let quality = StreamQuality {
        resolution,
        ..media.quality()
    };
    (quality != media.quality()).then_some(Intent::Quality(quality))
}

pub(super) fn hint(target: Target) -> Option<String> {
    match target {
        Target::Quality(Hit::Resolution(Resolution::Auto)) => {
            Some("The Mac sends what the link and the headset keep up with".into())
        }
        Target::Quality(Hit::Resolution(Resolution::Original)) => {
            Some("The film as it is, without converting it".into())
        }
        Target::Quality(Hit::Resolution(r)) => Some(format!("At most {}", name(r))),
        _ => None,
    }
}

pub(super) fn draw(c: &mut Canvas, media: &Media, hover: Option<Target>) {
    c.text(MARGIN, CONTENT_TOP + 34.0, 26.0, "Largest picture", WHITE);
    let chosen = media.quality().resolution;
    for (i, (resolution, label)) in CHOICES.iter().enumerate() {
        let (x, y, w, h) = rect(i);
        let fill = match (
            hover == Some(Target::Quality(Hit::Resolution(*resolution))),
            *resolution == chosen,
        ) {
            (true, _) => HOVER,
            (false, true) => ON,
            (false, false) => BUTTON,
        };
        c.rounded_rect(x, y, w, h, h / 2.0, fill);
        c.text_centred(x + w / 2.0, y + 37.0, 24.0, w - 16.0, label, WHITE);
    }
    let Some(playback) = media.playback() else {
        return;
    };
    let info = &playback.info;
    let mut now = match &playback.video {
        Some(video) => format!("Now {}×{}", video.width, video.height),
        None => String::new(),
    };
    if info.transcoded {
        now += " · converted on the Mac";
    }
    if info.kbps > 0 {
        now += &format!(" · {:.1} Mb/s", f64::from(info.kbps) / 1000.0);
    }
    c.text_fit(MARGIN, ROW_Y + PILL_H + 50.0, 22.0, CONTENT_W, &now, MUTED);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_is_hit_where_it_is_drawn() {
        for (i, (resolution, _)) in CHOICES.iter().enumerate() {
            let (x, y, w, h) = rect(i);
            assert_eq!(
                target_at((x + w / 2.0, y + h / 2.0)),
                Some(Target::Quality(Hit::Resolution(*resolution)))
            );
        }
    }
}
