//! The Files page: the folder on show as a grid of its entries with their pictures, the way up,
//! and the photo on the screen (docs/ARCHITECTURE.md § Media).

use openloop_protocol::{MediaEntry, MediaKind};

use super::{
    BUTTON, CONTENT_TOP, CONTENT_W, DISABLED, DISABLED_INK, FRONT, HOVER, LAYOUT, MARGIN, MUTED,
    Pager, Status, TILE_FILL, TILE_HOVER, Target, WHITE, capitalised, chevron, contains,
};
use crate::media::{Media, Thumb};
use crate::pictures::Picture;
use crate::ui::{Canvas, Image, Rect, Rgba, WHOLE};

const COLUMNS: usize = 5;
const ROWS: usize = 2;
const _: () = assert!(COLUMNS * ROWS == crate::media::PER_PAGE);
const GAP: f32 = 16.0;
const ROW_GAP: f32 = 10.0;
const GRID_TOP: f32 = 210.0;
const TILE: (f32, f32) = (
    (CONTENT_W - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32,
    138.0,
);
const PICTURE_H: f32 = 96.0;
const FOLDER: Rgba = [240, 182, 72, 255];
const FOLDER_TAB: Rgba = [214, 150, 50, 255];

pub(super) fn up_rect() -> Rect {
    (MARGIN, CONTENT_TOP, 104.0, 48.0)
}

pub(super) fn close_photo_rect() -> Rect {
    (LAYOUT.0 - MARGIN - 180.0, CONTENT_TOP, 180.0, 48.0)
}

/// The tile in `slot` of the page, left to right, top to bottom.
pub(super) fn tile_rect(slot: usize) -> Rect {
    let (column, row) = ((slot % COLUMNS) as f32, (slot / COLUMNS) as f32);
    (
        MARGIN + column * (TILE.0 + GAP),
        GRID_TOP + row * (TILE.1 + ROW_GAP),
        TILE.0,
        TILE.1,
    )
}

fn can_go_up(media: &Media) -> bool {
    media.listing().is_some_and(|l| !l.path.is_empty())
}

pub(super) fn target_at(media: &Media, at: (f32, f32)) -> Option<Target> {
    if can_go_up(media) && contains(up_rect(), at) {
        return Some(Target::Up);
    }
    if media.viewer().is_some() && contains(close_photo_rect(), at) {
        return Some(Target::ClosePhoto);
    }
    for (slot, (index, _)) in media.on_page().enumerate() {
        if contains(tile_rect(slot), at) {
            return Some(Target::Entry(index));
        }
    }
    let page = media.page();
    if page > 0 && contains(super::pager_rect(false), at) {
        return Some(Target::FilesPrevious);
    }
    if page + 1 < media.pages() && contains(super::pager_rect(true), at) {
        return Some(Target::FilesNext);
    }
    None
}

/// What choosing `target` would do, for the footer.
pub(super) fn hint(media: &Media, target: Target) -> Option<String> {
    match target {
        Target::Entry(index) => {
            let entry = media.entries().get(index)?;
            let what = match entry.kind {
                MediaKind::Folder | MediaKind::Drive => "Open",
                MediaKind::Image => "Show",
                MediaKind::Video => "Play",
                MediaKind::Audio => {
                    return Some(format!("Play {} and the rest of its folder", entry.name));
                }
                MediaKind::Other(_) => return None,
            };
            Some(format!("{what} {}", entry.name))
        }
        Target::Up => {
            let listing = media.listing()?;
            Some(if listing.parent.is_empty() {
                "Up to the places: home and the drives".to_owned()
            } else {
                format!("Up from {}", listing.title)
            })
        }
        Target::ClosePhoto => media.viewer().map(|v| format!("Close {}", v.name)),
        _ => None,
    }
}

pub(super) fn draw(c: &mut Canvas, media: &Media, status: &Status, hover: Option<Target>) {
    draw_header(c, media, hover);
    let centre = LAYOUT.0 / 2.0;
    let Some(listing) = media.listing() else {
        let computer = status.computer();
        let (title, detail) = if status.connected {
            (
                "Opening your home folder…".to_owned(),
                format!("{} is listing it", capitalised(computer)),
            )
        } else {
            (
                format!("Waiting for {computer}"),
                "Its files appear here once it connects".to_owned(),
            )
        };
        c.text_centred(centre, 320.0, 34.0, CONTENT_W, &title, WHITE);
        c.text_centred(centre, 364.0, 24.0, CONTENT_W, &detail, MUTED);
        return;
    };
    if listing.entries.is_empty() {
        c.text_centred(
            centre,
            320.0,
            34.0,
            CONTENT_W,
            "Nothing to show here",
            WHITE,
        );
        let detail = "Only folders, photos, movies and music are listed";
        c.text_centred(centre, 364.0, 24.0, CONTENT_W, detail, MUTED);
        return;
    }
    // By path: the photo on show may be from another folder than the one listed.
    let shown = media.viewer().map(|v| v.path.as_str());
    for (slot, (index, entry)) in media.on_page().enumerate() {
        let tile = Tile {
            rect: tile_rect(slot),
            entry,
            thumb: media.thumb(&entry.path),
            hovered: hover == Some(Target::Entry(index)),
            shown: shown == Some(entry.path.as_str()),
        };
        tile.draw(c);
    }
    let pager = Pager {
        page: media.page(),
        pages: media.pages(),
        previous: Target::FilesPrevious,
        next: Target::FilesNext,
    };
    pager.draw(c, hover);
}

fn draw_header(c: &mut Canvas, media: &Media, hover: Option<Target>) {
    let (x, y, w, h) = up_rect();
    let up = can_go_up(media);
    let fill = match (up, hover == Some(Target::Up)) {
        (true, true) => HOVER,
        (true, false) => BUTTON,
        (false, _) => DISABLED,
    };
    let ink = if up { WHITE } else { DISABLED_INK };
    c.rounded_rect(x, y, w, h, 18.0, fill);
    chevron(c, (x + 26.0, y + h / 2.0), 9.0, false, ink);
    c.text(x + 44.0, y + 33.0, 24.0, "Up", ink);
    let title = match media.listing() {
        Some(l) if !l.title.is_empty() => l.title.as_str(),
        Some(l) if l.path.is_empty() => "Places",
        _ => "",
    };
    let title_x = x + w + 18.0;
    let right = LAYOUT.0 - MARGIN;
    let viewing = media.viewer();
    let side_w = if viewing.is_some() {
        close_photo_rect().2 + 16.0
    } else {
        150.0
    };
    c.text_fit(
        title_x,
        y + 35.0,
        30.0,
        right - side_w - title_x,
        title,
        WHITE,
    );
    if viewing.is_some() {
        let (bx, by, bw, bh) = close_photo_rect();
        let fill = if hover == Some(Target::ClosePhoto) {
            HOVER
        } else {
            BUTTON
        };
        c.rounded_rect(bx, by, bw, bh, 18.0, fill);
        c.text_centred(
            bx + bw / 2.0,
            by + 33.0,
            24.0,
            bw - 16.0,
            "Close photo",
            WHITE,
        );
        return;
    }
    let count = media.entries().len();
    let side = if media.is_browsing() {
        "Listing…".to_owned()
    } else if media.listing().is_none() {
        String::new()
    } else if count == 1 {
        "1 item".to_owned()
    } else {
        format!("{count} items")
    };
    let width = c.measure(20.0, &side);
    c.text(right - width, y + 33.0, 20.0, &side, MUTED);
}

struct Tile<'a> {
    rect: Rect,
    entry: &'a MediaEntry,
    thumb: Option<&'a Thumb>,
    hovered: bool,
    /// The photo on the screen.
    shown: bool,
}

impl Tile<'_> {
    fn draw(&self, c: &mut Canvas) {
        let (x, y, w, h) = self.rect;
        if self.shown {
            c.rounded_rect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 21.0, FRONT);
        }
        let fill = if self.hovered { TILE_HOVER } else { TILE_FILL };
        c.rounded_rect(x, y, w, h, 18.0, fill);
        let area = (x + 8.0, y + 8.0, w - 16.0, PICTURE_H);
        let (ax, ay, aw, ah) = area;
        let middle = (ax + aw / 2.0, ay + ah / 2.0);
        let kind = self.entry.kind;
        match (kind, self.thumb) {
            (MediaKind::Folder, _) => folder_icon(c, middle, 64.0),
            (MediaKind::Drive, _) => drive_icon(c, middle, 72.0),
            (MediaKind::Audio, Some(Thumb::Ready(art))) => {
                draw_picture(c, area, art, false);
            }
            (MediaKind::Image | MediaKind::Video, Some(Thumb::Ready(picture))) => {
                draw_picture(c, area, picture, true);
            }
            (MediaKind::Image, _) => photo_icon(c, middle, 64.0),
            (MediaKind::Video, _) => film_icon(c, middle, 70.0),
            (MediaKind::Audio, _) => note_icon(c, middle, 64.0, MUTED),
            (MediaKind::Other(_), _) => {}
        }
        if kind == MediaKind::Video && matches!(self.thumb, Some(Thumb::Ready(_))) {
            let (bx, by) = (ax + 20.0, ay + ah - 20.0);
            c.rounded_rect(bx - 15.0, by - 15.0, 30.0, 30.0, 15.0, [10, 12, 16, 200]);
            play_triangle(c, (bx + 1.5, by), 11.0, WHITE);
        }
        c.text_centred(
            x + w / 2.0,
            y + 126.0,
            19.0,
            w - 16.0,
            &self.entry.name,
            WHITE,
        );
    }
}

/// `picture` in `area`: filling it, cut to its shape, or whole inside it.
pub(super) fn draw_picture(c: &mut Canvas, area: Rect, picture: &Picture, fill: bool) {
    let image = Image {
        rgba: &picture.rgba,
        width: picture.width,
        height: picture.height,
    };
    let (x, y, w, h) = area;
    let (aspect, room) = (picture.aspect(), w / h);
    if fill {
        let crop = if aspect > room {
            let share = room / aspect;
            [(1.0 - share) / 2.0, 0.0, share, 1.0]
        } else {
            let share = aspect / room;
            [0.0, (1.0 - share) / 2.0, 1.0, share]
        };
        c.picture(area, 10.0, &image, crop);
    } else {
        let (fw, fh) = if aspect > room {
            (w, w / aspect)
        } else {
            (h * aspect, h)
        };
        let rect = (x + (w - fw) / 2.0, y + (h - fh) / 2.0, fw, fh);
        c.picture(rect, 10.0, &image, WHOLE);
    }
}

fn circle(c: &mut Canvas, (x, y): (f32, f32), r: f32, color: Rgba) {
    c.rounded_rect(x - r, y - r, 2.0 * r, 2.0 * r, r, color);
}

pub(super) fn play_triangle(c: &mut Canvas, (x, y): (f32, f32), size: f32, ink: Rgba) {
    c.polygon(
        &[
            (x - size * 0.45, y - size * 0.6),
            (x + size * 0.6, y),
            (x - size * 0.45, y + size * 0.6),
        ],
        ink,
    );
}

pub(super) fn folder_icon(c: &mut Canvas, (x, y): (f32, f32), s: f32) {
    c.rounded_rect(
        x - s / 2.0,
        y - s * 0.38,
        s * 0.42,
        s * 0.22,
        s * 0.06,
        FOLDER_TAB,
    );
    c.rounded_rect(x - s / 2.0, y - s * 0.27, s, s * 0.64, s * 0.08, FOLDER);
}

pub(super) fn drive_icon(c: &mut Canvas, (x, y): (f32, f32), s: f32) {
    c.rounded_rect(
        x - s / 2.0,
        y - s * 0.22,
        s,
        s * 0.44,
        s * 0.1,
        [128, 138, 156, 255],
    );
    c.rounded_rect(
        x - s * 0.36,
        y - s * 0.035,
        s * 0.46,
        s * 0.07,
        s * 0.03,
        [70, 76, 90, 255],
    );
    circle(c, (x + s * 0.3, y), s * 0.06, [90, 220, 140, 255]);
}

pub(super) fn photo_icon(c: &mut Canvas, (x, y): (f32, f32), s: f32) {
    c.rounded_rect(
        x - s / 2.0,
        y - s * 0.38,
        s,
        s * 0.76,
        s * 0.08,
        [86, 128, 196, 255],
    );
    let light = [228, 234, 244, 255];
    c.polygon(
        &[
            (x - s * 0.4, y + s * 0.3),
            (x - s * 0.12, y - s * 0.1),
            (x + s * 0.14, y + s * 0.3),
        ],
        light,
    );
    c.polygon(
        &[
            (x - s * 0.02, y + s * 0.3),
            (x + s * 0.2, y),
            (x + s * 0.42, y + s * 0.3),
        ],
        light,
    );
    circle(
        c,
        (x + s * 0.24, y - s * 0.17),
        s * 0.08,
        [250, 214, 110, 255],
    );
}

pub(super) fn film_icon(c: &mut Canvas, (x, y): (f32, f32), s: f32) {
    c.rounded_rect(
        x - s / 2.0,
        y - s * 0.34,
        s,
        s * 0.68,
        s * 0.08,
        [58, 64, 80, 255],
    );
    let hole = [22, 25, 31, 255];
    for i in 0..5 {
        let hx = x - s * 0.4 + i as f32 * s * 0.2 - s * 0.04;
        c.rounded_rect(hx, y - s * 0.3, s * 0.08, s * 0.07, 2.0, hole);
        c.rounded_rect(hx, y + s * 0.23, s * 0.08, s * 0.07, 2.0, hole);
    }
    play_triangle(c, (x + s * 0.03, y), s * 0.24, WHITE);
}

pub(super) fn note_icon(c: &mut Canvas, (x, y): (f32, f32), s: f32, ink: Rgba) {
    circle(c, (x - s * 0.1, y + s * 0.22), s * 0.15, ink);
    c.rounded_rect(x + s * 0.0, y - s * 0.36, s * 0.07, s * 0.6, s * 0.02, ink);
    c.polygon(
        &[
            (x + s * 0.06, y - s * 0.36),
            (x + s * 0.34, y - s * 0.2),
            (x + s * 0.34, y - s * 0.06),
            (x + s * 0.06, y - s * 0.2),
        ],
        ink,
    );
}
