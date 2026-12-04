//! OpenLoop's in-headset menu. Horizon OS keeps the Meta button to itself, so holding the left
//! controller's menu button opens it instead; a short press still reaches the app, on release.
//! Either controller points at it and its trigger chooses. The app gets no button input while
//! the menu is open.
//!
//! It has two pages: the Mac's app library (docs/ARCHITECTURE.md § App library), which opens by
//! itself whenever the link is up and nothing streams, and the headset's settings.
//!
//! The panel is a curved section of a cylinder around the viewer (XR_KHR_composition_layer_cylinder),
//! or a flat quad on runtimes without that extension. The pointing controller shows a beam to the
//! panel and a cursor where it lands (`crate::pointer`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use openloop_protocol::{ControllerState, Pose, button};

use crate::library::{App, Library, Notice, Request};
use crate::pointer::{self, Beam, Cursor};
use crate::route::Route;
use crate::ui::{Canvas, Rgba};

const HOLD: Duration = Duration::from_millis(700);
/// How long a short press is shown to the app after the button is released.
const PULSE: Duration = Duration::from_millis(80);
/// How long a tile says it is starting or stopping without word from the Mac.
const PENDING_FOR: Duration = Duration::from_secs(20);
const LEFT: usize = 0;
const TRIGGER_DOWN: f32 = 0.6;

pub const PIXELS: (usize, usize) = (1600, 902);
/// Layout units: drawing and hit testing use these, the canvas scales them to pixels.
const LAYOUT: (f32, f32) = (1024.0, 1024.0 * PIXELS.1 as f32 / PIXELS.0 as f32);
pub const RADIUS_M: f32 = 1.2;
pub const ARC_M: f32 = 1.1;
pub const ASPECT: f32 = PIXELS.0 as f32 / PIXELS.1 as f32;
pub const CENTRAL_ANGLE: f32 = ARC_M / RADIUS_M;
const HEIGHT_M: f32 = ARC_M / ASPECT;
const BELOW_EYES_M: f32 = 0.1;

const MARGIN: f32 = 56.0;
const CONTENT_W: f32 = LAYOUT.0 - 2.0 * MARGIN;
const CONTENT_TOP: f32 = 150.0;
const COLUMNS: usize = 4;
const ROWS: usize = 2;
const PER_PAGE: usize = COLUMNS * ROWS;
const GAP: f32 = 20.0;
const TILE: (f32, f32) = (
    (CONTENT_W - GAP * (COLUMNS as f32 - 1.0)) / COLUMNS as f32,
    158.0,
);
const ICON: f32 = 80.0;
const FOOTER_BASELINE: f32 = 541.0;

const WHITE: Rgba = [240, 242, 246, 255];
const MUTED: Rgba = [150, 158, 172, 255];
const BACKGROUND: Rgba = [22, 25, 31, 238];
const BUTTON: Rgba = [42, 47, 56, 255];
const HOVER: Rgba = [56, 108, 224, 255];
const ON: Rgba = [40, 140, 106, 255];
const TILE_FILL: Rgba = [32, 36, 44, 255];
const TILE_HOVER: Rgba = [46, 76, 150, 255];
const FRONT: Rgba = [56, 108, 224, 255];
const STOP: Rgba = [172, 56, 60, 255];
const STOP_HOVER: Rgba = [222, 82, 86, 255];
const NOTICE: Rgba = [244, 186, 92, 255];
/// Fallback tile colours, picked by the app's name.
const SWATCHES: [Rgba; 6] = [
    [86, 110, 200, 255],
    [52, 146, 132, 255],
    [178, 96, 64, 255],
    [140, 84, 172, 255],
    [70, 130, 70, 255],
    [176, 70, 112, 255],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Curved,
    Flat,
}

impl Shape {
    pub fn size_m(self) -> (f32, f32) {
        (ARC_M, HEIGHT_M)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Recenter,
    TogglePassthrough,
    ToggleSharpening,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Recenter,
    Passthrough,
    Sharpening,
    Close,
}

const ITEMS: [(Item, &str); 4] = [
    (Item::Recenter, "Recenter view"),
    (Item::Passthrough, "Passthrough"),
    (Item::Sharpening, "Sharpening"),
    (Item::Close, "Close"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Library,
    Settings,
}

const PAGES: [(Page, &str); 2] = [(Page::Library, "Library"), (Page::Settings, "Settings")];

/// What the pointer is on. Tiles and stop buttons carry the app's index in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Tab(Page),
    Setting(Item),
    Tile(usize),
    Stop(usize),
    Previous,
    Next,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub connected: bool,
    pub video: Option<(u32, u32)>,
    pub passthrough: bool,
    /// Whether the headset's compositor sharpens the stream; `None` where it cannot.
    pub sharpening: Option<bool>,
    pub route: Option<Route>,
    /// A Mac on the Wi-Fi refused this headset, which it has not paired.
    pub unpaired: bool,
}

impl Status {
    /// Linked to the Mac with nothing streaming: the library is what the wearer needs.
    pub fn idle(&self) -> bool {
        self.connected && self.video.is_none()
    }
}

#[derive(Default)]
pub struct Outcome {
    pub command: Option<Command>,
    /// For the Mac.
    pub request: Option<Request>,
    /// Hand to give a short haptic tick.
    pub buzz: Option<usize>,
}

#[derive(Clone, Copy)]
struct Pending {
    request: Request,
    since: Instant,
}

/// Everything a redraw shows; the canvas is repainted only when it changes.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    hover: Option<Target>,
    status: Status,
    page: Page,
    shelf: usize,
    revision: u64,
    pending: Option<Request>,
    notice: Option<u64>,
}

pub struct Menu {
    shape: Shape,
    pressed_at: Option<Instant>,
    /// The current press has already opened or closed the menu.
    press_toggled: bool,
    pulse_until: Option<Instant>,
    /// The layer's pose in the tracking space; `None` while closed. For the curved panel it is
    /// the cylinder's centre, at the viewer.
    panel: Option<Pose>,
    /// The panel opened by itself on going idle, so it closes by itself when a stream starts.
    opened_for_idle: bool,
    was_idle: bool,
    page: Page,
    library: Arc<Library>,
    /// The library page shown.
    shelf: usize,
    pending: Option<Pending>,
    /// Notices up to this one have been read.
    dismissed: u64,
    pointer: usize,
    /// In layout units.
    cursor: Option<(f32, f32)>,
    beam: Option<Beam>,
    hover: Option<Target>,
    triggers: [bool; 2],
    drawn: Option<Shown>,
    pub canvas: Canvas,
}

impl Menu {
    pub fn new(shape: Shape) -> Self {
        Self::with_canvas(
            shape,
            Canvas::new(PIXELS.0, PIXELS.1, PIXELS.0 as f32 / LAYOUT.0),
        )
    }

    fn with_canvas(shape: Shape, canvas: Canvas) -> Self {
        Self {
            shape,
            pressed_at: None,
            press_toggled: false,
            pulse_until: None,
            panel: None,
            opened_for_idle: false,
            was_idle: false,
            page: Page::default(),
            library: Arc::default(),
            shelf: 0,
            pending: None,
            dismissed: 0,
            pointer: 1,
            cursor: None,
            beam: None,
            hover: None,
            triggers: [false; 2],
            drawn: None,
            canvas,
        }
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn panel(&self) -> Option<Pose> {
        self.panel
    }

    fn open(&mut self, head: &Pose) {
        self.panel = Some(self.place(head));
    }

    fn close(&mut self) {
        self.panel = None;
        self.opened_for_idle = false;
        self.cursor = None;
        self.beam = None;
        self.hover = None;
        self.drawn = None;
    }

    /// The pointing controller's beam while the panel is open and that controller is tracked.
    pub fn beam(&self) -> Option<Beam> {
        self.beam
    }

    /// Where the beam meets the panel, in canvas pixels.
    pub fn cursor(&self) -> Option<Cursor> {
        let (x, y) = self.cursor?;
        let scale = PIXELS.0 as f32 / LAYOUT.0;
        let pressed = if self.triggers[self.pointer] {
            pointer::PRESSED_SCALE
        } else {
            1.0
        };
        Some(Cursor {
            x: x * scale,
            y: y * scale,
            radius: pointer::CURSOR_RADIUS_M * PIXELS.0 as f32 / ARC_M * pressed,
        })
    }

    /// The network thread's latest snapshot; it settles a launch or stop the Mac has carried
    /// out or refused.
    pub fn set_library(&mut self, library: Arc<Library>) {
        self.library = library;
        self.shelf = self.shelf.min(pages(self.library.apps.len()) - 1);
        let Some(pending) = self.pending else {
            return;
        };
        let id = pending.request.id();
        let refused = self
            .library
            .notice
            .as_ref()
            .is_some_and(|n| n.seq > self.dismissed && n.id == id);
        let settled = match (pending.request, self.library.app(id)) {
            (_, None) => true,
            (Request::Launch(_), Some(app)) => app.in_front,
            (Request::Stop(_), Some(app)) => !app.running,
        };
        if refused || settled {
            self.pending = None;
        }
        if settled && !refused && matches!(pending.request, Request::Launch(_)) {
            self.close();
        }
    }

    /// Runs the menu on this sample and edits `controllers` into what the app should see.
    pub fn input(
        &mut self,
        controllers: &mut [ControllerState; 2],
        head: &Pose,
        status: &Status,
        now: Instant,
    ) -> Outcome {
        let mut out = Outcome::default();
        let idle = status.idle();
        if idle && !self.was_idle && self.panel.is_none() {
            self.open(head);
            self.page = Page::Library;
            self.opened_for_idle = true;
        } else if !idle && self.was_idle && self.opened_for_idle {
            self.close();
        }
        self.was_idle = idle;
        if self
            .pending
            .is_some_and(|p| now.duration_since(p.since) >= PENDING_FOR)
        {
            self.pending = None;
        }

        let menu_down = controllers[LEFT].buttons & button::MENU != 0;
        controllers[LEFT].buttons &= !button::MENU;
        match (menu_down, self.pressed_at) {
            (true, None) => {
                self.pressed_at = Some(now);
                self.press_toggled = false;
            }
            (true, Some(at)) if !self.press_toggled && now - at >= HOLD => {
                self.press_toggled = true;
                if self.panel.is_some() {
                    self.close();
                } else {
                    self.open(head);
                }
                out.buzz = Some(LEFT);
            }
            (false, Some(_)) => {
                self.pressed_at = None;
                if !self.press_toggled {
                    if self.panel.is_some() {
                        self.close();
                    } else {
                        self.pulse_until = Some(now + PULSE);
                    }
                }
            }
            _ => {}
        }
        match self.pulse_until {
            Some(until) if now < until => controllers[LEFT].buttons |= button::MENU,
            _ => self.pulse_until = None,
        }

        // Tracked while closed too, so a trigger held as the panel opens is not a pull.
        let mut pulled = [false; 2];
        for (hand, c) in controllers.iter().enumerate() {
            let down = c.active && c.trigger > TRIGGER_DOWN;
            pulled[hand] = down && !self.triggers[hand];
            self.triggers[hand] = down;
        }
        let Some(panel) = self.panel else {
            return out;
        };
        if let Some(hand) = pulled.iter().position(|&p| p) {
            self.pointer = hand;
        }
        let aim = &controllers[self.pointer];
        let cast = aim.active.then(|| self.cast(&panel, &aim.aim)).flatten();
        self.cursor = cast
            .and_then(|(_, at)| at)
            .map(|(u, v)| (u * LAYOUT.0, v * LAYOUT.1));
        self.beam = aim.active.then(|| beam(&aim.aim, cast, head)).flatten();
        self.hover = self
            .cursor
            .and_then(|at| target_at(self.page, &self.library, self.shelf, at));
        if pulled[self.pointer]
            && let Some(target) = self.hover
        {
            out.buzz = Some(self.pointer);
            self.choose(target, now, &mut out);
        }
        for c in controllers.iter_mut() {
            c.buttons = 0;
            c.touches = 0;
            c.trigger = 0.0;
            c.squeeze = 0.0;
            c.thumbstick = [0.0; 2];
        }
        out
    }

    fn choose(&mut self, target: Target, now: Instant, out: &mut Outcome) {
        match target {
            Target::Tab(page) => self.page = page,
            Target::Setting(Item::Recenter) => {
                out.command = Some(Command::Recenter);
                self.close();
            }
            // Both stay open so the result can be seen and switched back.
            Target::Setting(Item::Passthrough) => out.command = Some(Command::TogglePassthrough),
            Target::Setting(Item::Sharpening) => out.command = Some(Command::ToggleSharpening),
            Target::Setting(Item::Close) => self.close(),
            Target::Previous => self.shelf = self.shelf.saturating_sub(1),
            Target::Next => {
                self.shelf = (self.shelf + 1).min(pages(self.library.apps.len()) - 1);
            }
            Target::Tile(index) | Target::Stop(index) => {
                let Some(app) = self.library.apps.get(index) else {
                    return;
                };
                let request = match target {
                    Target::Stop(_) if app.running => Request::Stop(app.id),
                    Target::Stop(_) => return,
                    // Already on show: closing the menu is what shows it.
                    _ if app.in_front => {
                        self.close();
                        return;
                    }
                    _ => Request::Launch(app.id),
                };
                self.dismissed = self.library.notice.as_ref().map_or(0, |n| n.seq);
                self.pending = Some(Pending {
                    request,
                    since: now,
                });
                out.request = Some(request);
            }
        }
    }

    fn notice(&self) -> Option<&Notice> {
        self.library
            .notice
            .as_ref()
            .filter(|n| n.seq > self.dismissed)
    }

    /// Repaints the canvas if anything visible changed; `true` when it did.
    pub fn redraw(&mut self, status: Status) -> bool {
        // Redrawn only when what it shows changes: rasterising every frame stalls the frame loop.
        let shown = Shown {
            hover: self.hover,
            status,
            page: self.page,
            shelf: self.shelf,
            revision: self.library.revision,
            pending: self.pending.map(|p| p.request),
            notice: self.notice().map(|n| n.seq),
        };
        if self.drawn == Some(shown) {
            return false;
        }
        self.drawn = Some(shown);
        let (w, h) = LAYOUT;
        let notice = self.notice().cloned();
        let library = &*self.library;
        let c = &mut self.canvas;
        c.clear();
        c.rounded_rect(0.0, 0.0, w, h, 28.0, BACKGROUND);
        c.text(MARGIN, 84.0, 46.0, "OpenLoop", WHITE);
        let route = status.route.map_or(String::new(), |r| format!(" · {r}"));
        let status_line = match status {
            Status {
                connected: false,
                unpaired: true,
                ..
            } => "Waiting for the Mac · not paired for Wi-Fi".to_owned(),
            Status {
                connected: false, ..
            } => "Waiting for the Mac".to_owned(),
            Status {
                video: Some((vw, vh)),
                ..
            } => format!("Streaming from the Mac · {vw}×{vh}{route}"),
            Status { video: None, .. } => format!("Connected to the Mac{route}"),
        };
        c.text_fit(MARGIN, 122.0, 24.0, 540.0, &status_line, MUTED);
        for (page, label) in PAGES {
            let (x, y, bw, bh) = tab_rect(page);
            let fill = match (self.hover == Some(Target::Tab(page)), self.page == page) {
                (true, _) => HOVER,
                (false, true) => [64, 72, 88, 255],
                (false, false) => [34, 38, 46, 255],
            };
            c.rounded_rect(x, y, bw, bh, 30.0, fill);
            let ink = if self.page == page { WHITE } else { MUTED };
            c.text_centred(x + bw / 2.0, y + 40.0, 26.0, bw - 24.0, label, ink);
        }
        let hint = match self.page {
            Page::Settings => {
                draw_settings(c, self.hover, &status);
                None
            }
            Page::Library => {
                let pending = self.pending.map(|p| p.request);
                draw_library(c, library, &status, self.shelf, self.hover, pending);
                self.hover.and_then(|t| hint(library, t))
            }
        };
        let paged = self.page == Page::Library && pages(library.apps.len()) > 1;
        let room = if paged { 700.0 } else { CONTENT_W };
        match (&notice, hint) {
            (Some(notice), _) if self.page == Page::Library => {
                let name = library
                    .app(notice.id)
                    .map_or("The Mac", |a| a.name.as_str());
                let line = format!("{name}: {}", notice.text);
                c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, &line, NOTICE);
            }
            (_, Some(hint)) => c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, &hint, MUTED),
            _ => c.text_fit(
                MARGIN,
                FOOTER_BASELINE,
                22.0,
                room,
                "Point and pull the trigger to choose  ·  hold Menu to close",
                MUTED,
            ),
        }
        true
    }

    /// Upright and facing the way the head looks. The curved panel's cylinder is centred on
    /// the viewer; the flat one sits where the curve's middle would be.
    fn place(&self, head: &Pose) -> Pose {
        let forward = rotation(head) * Vec3::NEG_Z;
        let flat = Vec3::new(forward.x, 0.0, forward.z)
            .try_normalize()
            .unwrap_or(Vec3::NEG_Z);
        let yaw = (-flat.x).atan2(-flat.z);
        let mut centre = Vec3::from_array(head.position) - Vec3::Y * BELOW_EYES_M;
        if self.shape == Shape::Flat {
            centre += flat * RADIUS_M;
        }
        Pose {
            position: centre.to_array(),
            orientation: Quat::from_rotation_y(yaw).to_array(),
        }
    }

    /// How far along the aim ray it meets the panel's cylinder or plane, and where, as `(u, v)`
    /// in 0..1 from the top-left, when that is on the panel.
    fn cast(&self, panel: &Pose, aim: &Pose) -> Option<(f32, Option<(f32, f32)>)> {
        let facing = rotation(panel);
        let to_local = facing.inverse();
        let origin = to_local * (Vec3::from_array(aim.position) - Vec3::from_array(panel.position));
        let direction = to_local * (rotation(aim) * Vec3::NEG_Z);
        let (t, u, y) = match self.shape {
            Shape::Curved => {
                // The ray starts inside the cylinder, so the far root is where it leaves it.
                let a = direction.x * direction.x + direction.z * direction.z;
                let b = 2.0 * (origin.x * direction.x + origin.z * direction.z);
                let c = origin.x * origin.x + origin.z * origin.z - RADIUS_M * RADIUS_M;
                let discriminant = b * b - 4.0 * a * c;
                if a < 1e-6 || discriminant < 0.0 {
                    return None;
                }
                let t = (-b + discriminant.sqrt()) / (2.0 * a);
                if t <= 0.0 {
                    return None;
                }
                let p = origin + direction * t;
                // The visible arc is centred on -Z (angle 0) and widens towards +X on the right.
                (t, p.x.atan2(-p.z) / CENTRAL_ANGLE + 0.5, p.y)
            }
            Shape::Flat => {
                // A quad layer faces its pose's +Z.
                if direction.z > -1e-4 {
                    return None;
                }
                let t = -origin.z / direction.z;
                if t <= 0.0 {
                    return None;
                }
                let p = origin + direction * t;
                (t, p.x / ARC_M + 0.5, p.y)
            }
        };
        let v = 0.5 - y / HEIGHT_M;
        let on_panel = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
        Some((t, on_panel.then_some((u, v))))
    }
}

/// From the controller to the panel, or `REACH_M` into the room when the ray misses it. A miss
/// stops at the panel's surface too, so it never runs behind the panel, over which it is drawn.
fn beam(aim: &Pose, cast: Option<(f32, Option<(f32, f32)>)>, head: &Pose) -> Option<Beam> {
    let length = match cast {
        Some((t, Some(_))) => t,
        Some((t, None)) => t.min(pointer::REACH_M),
        None => pointer::REACH_M,
    };
    let from = Vec3::from_array(aim.position);
    let to = from + rotation(aim) * Vec3::NEG_Z * length;
    Beam::between(from, to, Vec3::from_array(head.position))
}

type Rect = (f32, f32, f32, f32);

fn contains((x, y, w, h): Rect, (px, py): (f32, f32)) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

fn tab_rect(page: Page) -> Rect {
    let (w, gap) = (168.0, 12.0);
    let right = LAYOUT.0 - MARGIN;
    match page {
        Page::Library => (right - 2.0 * w - gap, 36.0, w, 60.0),
        Page::Settings => (right - w, 36.0, w, 60.0),
    }
}

/// The two switches share the middle row.
fn button_rect(item: Item) -> Rect {
    let (left, width, gap) = (MARGIN, CONTENT_W, 24.0);
    let half = (width - gap) / 2.0;
    let row = |r: f32| CONTENT_TOP + 6.0 + r * 104.0;
    match item {
        Item::Recenter => (left, row(0.0), width, 88.0),
        Item::Passthrough => (left, row(1.0), half, 88.0),
        Item::Sharpening => (left + half + gap, row(1.0), half, 88.0),
        Item::Close => (left, row(2.0), width, 88.0),
    }
}

/// Library pages for `apps` apps; at least one, which may be empty.
fn pages(apps: usize) -> usize {
    apps.div_ceil(PER_PAGE).max(1)
}

/// The tile in `slot` of a page, left to right, top to bottom.
fn tile_rect(slot: usize) -> Rect {
    let (column, row) = ((slot % COLUMNS) as f32, (slot / COLUMNS) as f32);
    (
        MARGIN + column * (TILE.0 + GAP),
        CONTENT_TOP + row * (TILE.1 + GAP),
        TILE.0,
        TILE.1,
    )
}

/// A running app's stop button, in its tile's top-right corner.
fn stop_rect((x, y, w, _): Rect) -> Rect {
    (x + w - 52.0, y + 8.0, 44.0, 44.0)
}

fn pager_rect(next: bool) -> Rect {
    let x = if next {
        LAYOUT.0 - MARGIN - 64.0
    } else {
        776.0
    };
    (x, 506.0, 64.0, 52.0)
}

/// The apps of library page `shelf`, with their indices in the library.
fn on_page(library: &Library, shelf: usize) -> impl Iterator<Item = (usize, &App)> {
    library
        .apps
        .iter()
        .enumerate()
        .skip(shelf * PER_PAGE)
        .take(PER_PAGE)
}

fn target_at(page: Page, library: &Library, shelf: usize, at: (f32, f32)) -> Option<Target> {
    if let Some((page, _)) = PAGES.iter().find(|(p, _)| contains(tab_rect(*p), at)) {
        return Some(Target::Tab(*page));
    }
    match page {
        Page::Settings => ITEMS
            .iter()
            .find(|(item, _)| contains(button_rect(*item), at))
            .map(|(item, _)| Target::Setting(*item)),
        Page::Library => {
            for (slot, (index, app)) in on_page(library, shelf).enumerate() {
                let tile = tile_rect(slot);
                if app.running && contains(stop_rect(tile), at) {
                    return Some(Target::Stop(index));
                }
                if contains(tile, at) {
                    return Some(Target::Tile(index));
                }
            }
            let count = pages(library.apps.len());
            if shelf > 0 && contains(pager_rect(false), at) {
                return Some(Target::Previous);
            }
            if shelf + 1 < count && contains(pager_rect(true), at) {
                return Some(Target::Next);
            }
            None
        }
    }
}

/// What choosing `target` would do, for the footer.
fn hint(library: &Library, target: Target) -> Option<String> {
    let app = |i: usize| library.apps.get(i);
    match target {
        Target::Tile(i) => app(i).map(|a| match (a.running, a.in_front) {
            (_, true) => format!("{} is on show  ·  pull to close the menu", a.name),
            (true, false) => format!("Show {}", a.name),
            (false, false) => format!("Start {} on the Mac", a.name),
        }),
        Target::Stop(i) => app(i).map(|a| format!("Stop {} on the Mac", a.name)),
        _ => None,
    }
}

fn draw_settings(c: &mut Canvas, hover: Option<Target>, status: &Status) {
    for (item, label) in ITEMS {
        let (x, y, bw, bh) = button_rect(item);
        let on = match item {
            Item::Passthrough => status.passthrough,
            Item::Sharpening => status.sharpening == Some(true),
            _ => false,
        };
        let fill = match (hover == Some(Target::Setting(item)), on) {
            (true, _) => HOVER,
            (false, true) => ON,
            (false, false) => BUTTON,
        };
        c.rounded_rect(x, y, bw, bh, 22.0, fill);
        let label = match (item, on) {
            (Item::Passthrough, true) => "Passthrough  ·  on",
            (Item::Passthrough, false) => "Passthrough  ·  off",
            (Item::Sharpening, true) => "Sharpening  ·  on",
            (Item::Sharpening, false) if status.sharpening.is_none() => "Sharpening  ·  n/a",
            (Item::Sharpening, false) => "Sharpening  ·  off",
            _ => label,
        };
        c.text(x + 36.0, y + 58.0, 36.0, label, WHITE);
    }
}

fn draw_library(
    c: &mut Canvas,
    library: &Library,
    status: &Status,
    shelf: usize,
    hover: Option<Target>,
    pending: Option<Request>,
) {
    let centre = LAYOUT.0 / 2.0;
    if library.apps.is_empty() {
        let (title, detail) = if status.connected {
            ("No apps in the library", "Add apps in OpenLoop on the Mac")
        } else if status.unpaired {
            (
                "Pair this headset with the Mac",
                "Link it up over USB once, or run openloopd wifi pair on the Mac",
            )
        } else {
            (
                "Waiting for the Mac",
                "Its apps appear here once it connects",
            )
        };
        c.text_centred(centre, 300.0, 34.0, CONTENT_W, title, WHITE);
        c.text_centred(centre, 344.0, 24.0, CONTENT_W, detail, MUTED);
        return;
    }
    for (slot, (index, app)) in on_page(library, shelf).enumerate() {
        let pending = pending.filter(|r| r.id() == app.id);
        draw_tile(c, tile_rect(slot), app, hover, index, pending);
    }
    let count = pages(library.apps.len());
    if count > 1 {
        for (next, label, enabled) in [(false, "‹", shelf > 0), (true, "›", shelf + 1 < count)]
        {
            let (x, y, w, h) = pager_rect(next);
            let target = if next { Target::Next } else { Target::Previous };
            let fill = match (enabled, hover == Some(target)) {
                (true, true) => HOVER,
                (true, false) => BUTTON,
                (false, _) => [30, 33, 40, 255],
            };
            c.rounded_rect(x, y, w, h, 22.0, fill);
            let ink = if enabled { WHITE } else { [80, 86, 98, 255] };
            c.text_centred(x + w / 2.0, y + 40.0, 40.0, w, label, ink);
        }
        let label = format!("{} / {count}", shelf + 1);
        let between = (pager_rect(false).0 + 64.0 + pager_rect(true).0) / 2.0;
        c.text_centred(between, FOOTER_BASELINE, 20.0, 64.0, &label, MUTED);
    }
}

fn draw_tile(
    c: &mut Canvas,
    rect: Rect,
    app: &App,
    hover: Option<Target>,
    index: usize,
    pending: Option<Request>,
) {
    let (x, y, w, h) = rect;
    let fill = if hover == Some(Target::Tile(index)) {
        TILE_HOVER
    } else {
        TILE_FILL
    };
    if app.in_front {
        c.rounded_rect(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 23.0, FRONT);
    }
    c.rounded_rect(x, y, w, h, 20.0, fill);
    let (ix, iy) = (x + (w - ICON) / 2.0, y + 12.0);
    match &app.icon {
        Some(icon) => c.image(ix, iy, ICON, ICON, 18.0, &icon.rgba, icon.size),
        None => {
            let pick = app.name.bytes().map(usize::from).sum::<usize>() % SWATCHES.len();
            c.rounded_rect(ix, iy, ICON, ICON, 18.0, SWATCHES[pick]);
            let initial: String = app
                .name
                .chars()
                .find(|ch| ch.is_alphanumeric())
                .map_or_else(|| "?".into(), |ch| ch.to_uppercase().collect());
            c.text_centred(ix + ICON / 2.0, iy + 56.0, 44.0, ICON, &initial, WHITE);
        }
    }
    c.text_centred(x + w / 2.0, y + 120.0, 24.0, w - 24.0, &app.name, WHITE);
    let badge = match (pending, app.in_front, app.running) {
        (Some(Request::Launch(_)), ..) => Some(("Starting…", BUTTON)),
        (Some(Request::Stop(_)), ..) => Some(("Stopping…", BUTTON)),
        (None, true, _) => Some(("In front", FRONT)),
        (None, false, true) => Some(("Running", ON)),
        (None, false, false) => None,
    };
    if let Some((label, color)) = badge {
        let bw = c.measure(16.0, label) + 24.0;
        c.rounded_rect(x + (w - bw) / 2.0, y + 130.0, bw, 22.0, 11.0, color);
        c.text_centred(x + w / 2.0, y + 146.5, 16.0, bw, label, WHITE);
    }
    if app.running && pending.is_none() {
        let (sx, sy, sw, sh) = stop_rect(rect);
        let fill = if hover == Some(Target::Stop(index)) {
            STOP_HOVER
        } else {
            STOP
        };
        c.rounded_rect(sx, sy, sw, sh, sw / 2.0, fill);
        c.rounded_rect(sx + 14.0, sy + 14.0, 16.0, 16.0, 3.0, WHITE);
    }
}

fn rotation(p: &Pose) -> Quat {
    Quat::from_array(p.orientation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Icon;
    use crate::ui::load_font;
    use crate::ui::tests::HOST_FONT;

    fn app(id: u32, name: &str, running: bool, in_front: bool) -> App {
        App {
            id,
            name: name.into(),
            running,
            in_front,
            icon: None,
        }
    }

    fn library(apps: Vec<App>) -> Arc<Library> {
        Arc::new(Library {
            apps,
            notice: None,
            revision: 1,
        })
    }

    fn status(connected: bool, video: Option<(u32, u32)>) -> Status {
        Status {
            connected,
            video,
            passthrough: false,
            sharpening: Some(true),
            route: connected.then_some(Route::UsbNetwork),
            unpaired: false,
        }
    }

    fn centre((x, y, w, h): Rect) -> (f32, f32) {
        (x + w / 2.0, y + h / 2.0)
    }

    fn menu() -> Menu {
        Menu::with_canvas(Shape::Curved, Canvas::with_font(4, 4, 1.0, None))
    }

    const HEAD: Pose = Pose {
        position: [0.0, 1.6, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
    };

    fn step(m: &mut Menu, status: &Status) -> Outcome {
        let mut controllers = [ControllerState::default(); 2];
        m.input(&mut controllers, &HEAD, status, Instant::now())
    }

    #[test]
    fn the_layout_fits_the_panel() {
        for slot in 0..PER_PAGE {
            let (x, y, w, h) = tile_rect(slot);
            assert!(x >= MARGIN - 0.01 && x + w <= LAYOUT.0 - MARGIN + 0.01);
            assert!(y >= CONTENT_TOP && y + h <= pager_rect(false).1);
            let (sx, sy, sw, sh) = stop_rect((x, y, w, h));
            assert!(sx > x && sy > y && sx + sw < x + w && sy + sh < y + h);
        }
        let (_, y, _, h) = pager_rect(true);
        assert!(y + h <= LAYOUT.1);
        let (_, close_y, _, close_h) = button_rect(Item::Close);
        assert!(close_y + close_h <= pager_rect(false).1);
    }

    #[test]
    fn pages_hold_eight_apps() {
        assert_eq!(pages(0), 1);
        assert_eq!(pages(8), 1);
        assert_eq!(pages(9), 2);
        let lib = library((0..10).map(|i| app(i, "x", false, false)).collect());
        let at = |shelf, point| target_at(Page::Library, &lib, shelf, point);
        assert_eq!(at(1, centre(tile_rect(0))), Some(Target::Tile(8)));
        assert_eq!(at(1, centre(tile_rect(2))), None);
        assert_eq!(at(0, centre(pager_rect(true))), Some(Target::Next));
        assert_eq!(at(0, centre(pager_rect(false))), None);
        assert_eq!(at(1, centre(pager_rect(true))), None);
        assert_eq!(at(1, centre(pager_rect(false))), Some(Target::Previous));
    }

    #[test]
    fn a_running_app_has_a_stop_button_and_a_stopped_one_does_not() {
        let lib = library(vec![app(1, "A", true, false), app(2, "B", false, false)]);
        let at = |point| target_at(Page::Library, &lib, 0, point);
        let on_stop = |slot| centre(stop_rect(tile_rect(slot)));
        assert_eq!(at(on_stop(0)), Some(Target::Stop(0)));
        assert_eq!(at(on_stop(1)), Some(Target::Tile(1)));
        assert_eq!(at(centre(tile_rect(0))), Some(Target::Tile(0)));
    }

    #[test]
    fn tabs_and_settings_are_hit_on_their_page() {
        let lib = library(vec![]);
        assert_eq!(
            target_at(Page::Library, &lib, 0, centre(tab_rect(Page::Settings))),
            Some(Target::Tab(Page::Settings))
        );
        assert_eq!(
            target_at(Page::Settings, &lib, 0, centre(button_rect(Item::Recenter))),
            Some(Target::Setting(Item::Recenter))
        );
        assert_eq!(target_at(Page::Library, &lib, 0, (4.0, 4.0)), None);
    }

    #[test]
    fn choosing_tiles_asks_the_mac() {
        let mut m = menu();
        m.set_library(library(vec![
            app(10, "Kenbu", false, false),
            app(11, "Other", true, false),
            app(12, "Shown", true, true),
        ]));
        m.panel = Some(HEAD);
        let now = Instant::now();
        let choose = |m: &mut Menu, target| {
            let mut out = Outcome::default();
            m.choose(target, now, &mut out);
            out.request
        };
        assert_eq!(choose(&mut m, Target::Tile(0)), Some(Request::Launch(10)));
        assert_eq!(choose(&mut m, Target::Tile(1)), Some(Request::Launch(11)));
        assert_eq!(choose(&mut m, Target::Stop(1)), Some(Request::Stop(11)));
        assert_eq!(choose(&mut m, Target::Stop(0)), None, "nothing to stop");
        assert_eq!(
            choose(&mut m, Target::Tile(9)),
            None,
            "no such app any more"
        );
        assert!(m.panel.is_some());
        assert_eq!(choose(&mut m, Target::Tile(2)), None);
        assert!(
            m.panel.is_none(),
            "the app on show is shown by closing the menu"
        );
    }

    #[test]
    fn a_launch_settles_when_the_app_comes_to_the_front_and_closes_the_menu() {
        let mut m = menu();
        m.set_library(library(vec![app(1, "Kenbu", false, false)]));
        m.panel = Some(HEAD);
        m.choose(Target::Tile(0), Instant::now(), &mut Outcome::default());
        m.set_library(library(vec![app(1, "Kenbu", true, false)]));
        assert!(m.pending.is_some(), "running but not yet in front");
        m.set_library(library(vec![app(1, "Kenbu", true, true)]));
        assert!(m.pending.is_none());
        assert!(m.panel.is_none());
    }

    #[test]
    fn a_stop_settles_when_the_app_stops() {
        let mut m = menu();
        m.set_library(library(vec![app(1, "Kenbu", true, false)]));
        m.panel = Some(HEAD);
        m.choose(Target::Stop(0), Instant::now(), &mut Outcome::default());
        m.set_library(library(vec![app(1, "Kenbu", false, false)]));
        assert!(m.pending.is_none());
        assert!(m.panel.is_some(), "the library stays up after a stop");
    }

    #[test]
    fn a_notice_ends_the_wait_and_shows_until_the_next_choice() {
        let mut m = menu();
        let apps = vec![app(1, "Kenbu", false, false)];
        m.set_library(library(apps.clone()));
        m.panel = Some(HEAD);
        m.choose(Target::Tile(0), Instant::now(), &mut Outcome::default());
        m.set_library(Arc::new(Library {
            apps,
            notice: Some(Notice {
                seq: 1,
                id: 1,
                text: "it quit at once".into(),
            }),
            revision: 2,
        }));
        assert!(m.pending.is_none());
        assert!(m.panel.is_some());
        assert_eq!(m.notice().map(|n| n.seq), Some(1));
        m.choose(Target::Tile(0), Instant::now(), &mut Outcome::default());
        assert!(m.notice().is_none(), "read once the wearer tries again");
    }

    #[test]
    fn a_pending_launch_gives_up_after_a_while() {
        let mut m = menu();
        m.set_library(library(vec![app(1, "Kenbu", false, false)]));
        let start = Instant::now();
        m.choose(Target::Tile(0), start, &mut Outcome::default());
        let mut controllers = [ControllerState::default(); 2];
        let s = status(true, Some((1, 1)));
        m.input(&mut controllers, &HEAD, &s, start + PENDING_FOR);
        assert!(m.pending.is_none());
    }

    #[test]
    fn going_idle_opens_the_library_and_a_stream_closes_it() {
        let mut m = menu();
        step(&mut m, &status(false, None));
        assert!(m.panel.is_none(), "not while waiting for the Mac");
        m.page = Page::Settings;
        step(&mut m, &status(true, None));
        assert!(m.panel.is_some());
        assert_eq!(m.page, Page::Library);
        step(&mut m, &status(true, Some((3360, 1760))));
        assert!(m.panel.is_none());
    }

    #[test]
    fn a_library_closed_while_idle_stays_closed_until_the_next_time() {
        let mut m = menu();
        step(&mut m, &status(true, None));
        m.close();
        step(&mut m, &status(true, None));
        assert!(m.panel.is_none());
        step(&mut m, &status(true, Some((10, 10))));
        step(&mut m, &status(true, None));
        assert!(m.panel.is_some(), "the stream ended");
    }

    #[test]
    fn a_menu_opened_by_hand_stays_when_a_stream_starts() {
        let mut m = menu();
        step(&mut m, &status(true, None));
        m.close();
        m.open(&HEAD);
        step(&mut m, &status(true, Some((10, 10))));
        assert!(m.panel.is_some());
    }

    #[test]
    fn a_trigger_held_as_the_panel_opens_is_not_a_pull() {
        let mut m = menu();
        m.set_library(library(vec![app(1, "Kenbu", false, false)]));
        let mut controllers = [ControllerState::default(); 2];
        controllers[1].active = true;
        controllers[1].trigger = 1.0;
        let closed = status(false, None);
        m.input(&mut controllers.clone(), &HEAD, &closed, Instant::now());
        let out = m.input(&mut controllers, &HEAD, &status(true, None), Instant::now());
        assert!(m.panel.is_some());
        assert_eq!(out.request, None);
        assert_eq!(out.buzz, None);
    }

    #[test]
    fn the_shelf_page_shrinks_with_the_library() {
        let mut m = menu();
        m.set_library(library(
            (0..20).map(|i| app(i, "x", false, false)).collect(),
        ));
        m.shelf = 2;
        m.set_library(library(vec![app(1, "x", false, false)]));
        assert_eq!(m.shelf, 0);
    }

    #[test]
    fn looking_ahead_points_at_the_panel_middle() {
        let m = menu();
        let panel = m.place(&HEAD);
        let (_, at) = m.cast(&panel, &HEAD).unwrap();
        let (u, v) = at.unwrap();
        assert!((u - 0.5).abs() < 1e-3);
        assert!(v < 0.5, "the panel sits below the eyes");
    }

    /// The right controller held low and ahead, aiming along `direction`.
    fn aiming(direction: Vec3) -> [ControllerState; 2] {
        let mut controllers = [ControllerState::default(); 2];
        controllers[1].active = true;
        controllers[1].aim = Pose {
            position: [0.15, 1.3, -0.3],
            orientation: Quat::from_rotation_arc(Vec3::NEG_Z, direction.normalize()).to_array(),
        };
        controllers
    }

    fn point(m: &mut Menu, mut controllers: [ControllerState; 2]) {
        m.input(&mut controllers, &HEAD, &status(true, None), Instant::now());
    }

    fn beam_end(beam: &Beam) -> Vec3 {
        let q = Quat::from_array(beam.pose.orientation);
        Vec3::from_array(beam.pose.position) + q * Vec3::Y * beam.length / 2.0
    }

    #[test]
    fn the_beam_ends_where_it_meets_the_curved_panel() {
        let mut m = menu();
        point(&mut m, aiming(Vec3::new(0.0, 0.1, -1.0)));
        let beam = m.beam().unwrap();
        let start = Vec3::from_array(aiming(Vec3::NEG_Z)[1].aim.position);
        let from = Vec3::from_array(beam.pose.position) * 2.0 - beam_end(&beam);
        assert!(from.distance(start) < 1e-4, "starts at the aim pose");
        let centre = Vec3::from_array(m.panel().unwrap().position);
        let end = beam_end(&beam) - centre;
        assert!((Vec3::new(end.x, 0.0, end.z).length() - RADIUS_M).abs() < 1e-3);
        let cursor = m.cursor().unwrap();
        assert!(
            cursor.x > PIXELS.0 as f32 / 2.0,
            "right of the middle, as the hand is"
        );
        assert!(
            cursor.radius > 10.0 && cursor.radius < 40.0,
            "{}",
            cursor.radius
        );
    }

    #[test]
    fn the_beam_ends_where_it_meets_the_flat_panel() {
        let mut m = Menu::with_canvas(Shape::Flat, Canvas::with_font(4, 4, 1.0, None));
        point(&mut m, aiming(Vec3::new(0.1, 0.0, -1.0)));
        let panel = m.panel().unwrap();
        let local = rotation(&panel).inverse()
            * (beam_end(&m.beam().unwrap()) - Vec3::from_array(panel.position));
        assert!(local.z.abs() < 1e-3, "on the quad's plane: {local}");
        assert!(m.cursor().is_some());
    }

    #[test]
    fn a_miss_shows_a_short_beam_and_no_cursor() {
        let mut m = menu();
        point(&mut m, aiming(Vec3::new(0.0, -1.0, -0.2)));
        assert!(m.cursor().is_none());
        assert!(m.hover.is_none());
        let beam = m.beam().unwrap();
        assert!(beam.length <= pointer::REACH_M + 1e-4 && beam.length > 0.3);
    }

    #[test]
    fn only_the_pointing_hand_has_a_beam_while_the_panel_is_open() {
        let mut m = menu();
        let mut controllers = aiming(Vec3::NEG_Z);
        controllers[1].active = false;
        controllers[0].active = true;
        controllers[0].aim = aiming(Vec3::NEG_Z)[1].aim;
        point(&mut m, controllers);
        assert!(m.panel().is_some());
        assert!(
            m.beam().is_none(),
            "the right hand points and is not tracked"
        );
        controllers[0].trigger = 1.0;
        point(&mut m, controllers);
        assert!(m.beam().is_some(), "a pull hands the pointer to the left");
        m.close();
        assert!(m.beam().is_none() && m.cursor().is_none());
    }

    #[test]
    fn the_cursor_tightens_while_the_trigger_is_held() {
        let mut m = menu();
        let mut controllers = aiming(Vec3::NEG_Z);
        point(&mut m, controllers);
        let resting = m.cursor().unwrap().radius;
        controllers[1].trigger = 1.0;
        point(&mut m, controllers);
        let held = m.cursor().unwrap().radius;
        assert!((held - resting * pointer::PRESSED_SCALE).abs() < 1e-3);
    }

    #[test]
    fn redraw_only_on_change() {
        let mut m = menu();
        let s = status(true, None);
        assert!(m.redraw(s));
        assert!(!m.redraw(s));
        m.set_library(library(vec![app(1, "A", false, false)]));
        assert!(m.redraw(s));
        assert!(!m.redraw(s));
    }

    fn sample_icon(size: usize, hue: [f32; 3]) -> Arc<Icon> {
        let mut rgba = Vec::with_capacity(size * size * 4);
        let r = size as f32 / 2.0;
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
                let d = dx.hypot(dy);
                let alpha = (r - d).clamp(0.0, 1.0);
                let shade = 0.55 + 0.45 * (1.0 - y as f32 / size as f32);
                let ring = if (r * 0.45..r * 0.6).contains(&d) {
                    1.0
                } else {
                    shade
                };
                rgba.extend(hue.map(|h| (h * ring * 255.0) as u8));
                rgba.push((alpha * 255.0) as u8);
            }
        }
        Arc::new(Icon { size, rgba })
    }

    fn sample_library() -> Library {
        let mut apps = vec![
            app(1, "Kenbu", true, true),
            app(2, "hello_xr", true, false),
            app(3, "Godot Hello", false, false),
            app(
                4,
                "An Application With A Very Long Name Indeed",
                false,
                false,
            ),
            app(5, "Blender", false, false),
            app(6, "Unity Sample", false, false),
            app(7, "Beat Rhythm", false, false),
            app(8, "Viewer", false, false),
            app(9, "Ninth", false, false),
            app(10, "Tenth", true, false),
        ];
        apps[0].icon = Some(sample_icon(128, [0.95, 0.35, 0.25]));
        apps[2].icon = Some(sample_icon(128, [0.3, 0.6, 0.95]));
        apps[4].icon = Some(sample_icon(64, [0.95, 0.6, 0.2]));
        Library {
            apps,
            notice: Some(Notice {
                seq: 1,
                id: 3,
                text: "could not start: the app quit before it showed a frame".into(),
            }),
            revision: 7,
        }
    }

    /// The point of the curved panel at `(x, y)` in layout units.
    fn surface_point(m: &Menu, (x, y): (f32, f32)) -> Vec3 {
        let panel = m.panel().unwrap();
        let angle = (x / LAYOUT.0 - 0.5) * CENTRAL_ANGLE;
        let local = Vec3::new(
            RADIUS_M * angle.sin(),
            (0.5 - y / LAYOUT.1) * HEIGHT_M,
            -RADIUS_M * angle.cos(),
        );
        Vec3::from_array(panel.position) + rotation(&panel) * local
    }

    /// The panel shader's cursor, on the CPU, as the headset shows it over the canvas.
    fn draw_cursor(c: &mut Canvas, cursor: Cursor) {
        let ink = pointer::CURSOR_INK.map(pointer::to_linear);
        for y in 0..c.height {
            for x in 0..c.width {
                let d = (x as f32 + 0.5 - cursor.x).hypot(y as f32 + 0.5 - cursor.y);
                let (cover, shadow) = pointer::cursor_cover(d, cursor.radius);
                if cover == 0.0 && shadow == 0.0 {
                    continue;
                }
                let i = (y * c.width + x) * 4;
                let px = &mut c.pixels[i..i + 4];
                let mut lin: [f32; 4] = [0, 1, 2, 3].map(|n| {
                    if n == 3 {
                        f32::from(px[3]) / 255.0
                    } else {
                        pointer::to_linear(px[n])
                    }
                });
                for v in &mut lin {
                    *v *= 1.0 - shadow;
                }
                lin[3] += shadow;
                for n in 0..4 {
                    let src = if n == 3 { cover } else { ink[n] * cover };
                    lin[n] = src + lin[n] * (1.0 - cover);
                }
                for n in 0..3 {
                    px[n] = pointer::to_srgb(lin[n]);
                }
                px[3] = (lin[3] * 255.0).round() as u8;
            }
        }
    }

    /// An uncompressed PNG of `c` over the placeholder's colour, as the headset shows it.
    fn write_png(path: &std::path::Path, c: &Canvas) {
        fn crc(bytes: &[u8]) -> u32 {
            let mut crc = !0u32;
            for &b in bytes {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        0xEDB8_8320 ^ (crc >> 1)
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let start = out.len();
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let sum = crc(&out[start..]);
            out.extend_from_slice(&sum.to_be_bytes());
        }
        let backdrop = [15.0, 20.0, 28.0];
        let mut raw = Vec::new();
        for row in c.pixels.chunks(c.width * 4) {
            raw.push(0);
            for p in row.chunks(4) {
                let keep = 1.0 - f32::from(p[3]) / 255.0;
                for n in 0..3 {
                    raw.push((f32::from(p[n]) + backdrop[n] * keep).round() as u8);
                }
            }
        }
        let mut z = vec![0x78, 0x01];
        let blocks: Vec<_> = raw.chunks(65_535).collect();
        for (i, block) in blocks.iter().enumerate() {
            z.push(u8::from(i + 1 == blocks.len()));
            let len = block.len() as u16;
            z.extend_from_slice(&len.to_le_bytes());
            z.extend_from_slice(&(!len).to_le_bytes());
            z.extend_from_slice(block);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in &raw {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend_from_slice(&(b << 16 | a).to_be_bytes());
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut header = Vec::new();
        header.extend_from_slice(&(c.width as u32).to_be_bytes());
        header.extend_from_slice(&(c.height as u32).to_be_bytes());
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &header);
        chunk(&mut png, b"IDAT", &z);
        chunk(&mut png, b"IEND", &[]);
        std::fs::write(path, png).unwrap();
    }

    /// Draws the panel in several states to PNGs, to look at:
    /// `OPENLOOP_MENU_PNG=<dir> cargo test -p openloop-quest menu::tests::render`.
    #[test]
    fn render() {
        let Some(dir) = std::env::var_os("OPENLOOP_MENU_PNG") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shoot = |name: &str, set: &dyn Fn(&mut Menu) -> Status| {
            let font = load_font(HOST_FONT);
            let canvas = Canvas::with_font(PIXELS.0, PIXELS.1, PIXELS.0 as f32 / LAYOUT.0, font);
            let mut m = Menu::with_canvas(Shape::Curved, canvas);
            let s = set(&mut m);
            m.redraw(s);
            if let Some(cursor) = m.cursor() {
                draw_cursor(&mut m.canvas, cursor);
            }
            write_png(&dir.join(format!("{name}.png")), &m.canvas);
        };
        shoot("library", &|m| {
            m.set_library(Arc::new(sample_library()));
            m.hover = Some(Target::Tile(2));
            status(true, None)
        });
        shoot("library-stop-hover", &|m| {
            let mut lib = sample_library();
            lib.notice = None;
            m.set_library(Arc::new(lib));
            m.hover = Some(Target::Stop(1));
            m.pending = Some(Pending {
                request: Request::Launch(3),
                since: Instant::now(),
            });
            status(true, Some((3360, 1760)))
        });
        shoot("library-page-2", &|m| {
            m.set_library(Arc::new(sample_library()));
            m.dismissed = 1;
            m.shelf = 1;
            m.hover = Some(Target::Previous);
            status(true, None)
        });
        shoot("library-empty", &|_| status(true, None));
        shoot("library-waiting", &|_| status(false, None));
        shoot("library-pointer", &|m| {
            let mut lib = sample_library();
            lib.notice = None;
            m.set_library(Arc::new(lib));
            m.dismissed = 1;
            m.open(&HEAD);
            let at = centre(tile_rect(1));
            let to = surface_point(m, at);
            point(m, aiming(to - Vec3::new(0.15, 1.3, -0.3)));
            assert_eq!(m.hover, Some(Target::Tile(1)));
            status(true, None)
        });
        let (w, h) = pointer::BEAM_TEXELS;
        let mut beam = Canvas::with_font(w, h, 1.0, None);
        pointer::paint_beam(&mut beam.pixels, (w, h));
        write_png(&dir.join("beam.png"), &beam);
        shoot("settings", &|m| {
            m.page = Page::Settings;
            m.hover = Some(Target::Setting(Item::Passthrough));
            status(true, Some((3360, 1760)))
        });
    }
}
