//! OpenLoop's in-headset menu. Horizon OS keeps the Meta button to itself, so holding the left
//! controller's menu button opens it instead; a short press still reaches a streaming app, on
//! release, and opens and closes the menu while nothing streams. Either controller points at it
//! and its trigger chooses. The app gets no button input while the menu is open.
//!
//! Its pages: the Mac's app library (docs/ARCHITECTURE.md § App library), which opens by itself
//! whenever the link is up and nothing streams; the wearer's files on the Mac and what plays from
//! them (§ Media); and the headset's settings. With the menu closed and nothing streaming, the
//! buttons and thumbsticks step through photos and play movies and music. The screen's size, curve
//! and theatre are chosen on the Playing page for a movie and on the Settings page.
//!
//! The panel is a curved section of a cylinder around the viewer (XR_KHR_composition_layer_cylinder),
//! or a flat quad on runtimes without that extension. The pointing controller shows a beam to the
//! panel and a cursor where it lands (`crate::pointer`).

mod controls;
mod files;
mod playing;
mod quality;
mod tracks;

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{Quat, Vec3};
use openloop_protocol::{ClientTime, ControllerState, HostSystem, MediaControl, Pose, button};

use crate::library::{App, Library, Notice, Request};
use crate::media::{Intent, Media, SKIP_US};
use crate::pointer::{self, Beam, Cursor};
use crate::route::Route;
use crate::screen::View;
use crate::ui::{Canvas, Rect, Rgba};

const HOLD: Duration = Duration::from_millis(700);
/// How long a short press is shown to the app after the button is released.
const PULSE: Duration = Duration::from_millis(80);
/// How long a tile says it is starting or stopping without word from the Mac.
const PENDING_FOR: Duration = Duration::from_secs(20);
const LEFT: usize = 0;
const RIGHT: usize = 1;
const TRIGGER_DOWN: f32 = 0.6;
/// A thumbstick pushed past this steps once, then again every [`REPEAT_EVERY`] from
/// [`REPEAT_AFTER`] on while it stays pushed; it is let go below [`STICK_RELEASED`].
const STICK_PUSHED: f32 = 0.7;
const STICK_RELEASED: f32 = 0.4;
const REPEAT_AFTER: Duration = Duration::from_millis(450);
const REPEAT_EVERY: Duration = Duration::from_millis(180);

pub const PIXELS: (usize, usize) = (1600, 902);
/// Layout units: drawing and hit testing use these, the canvas scales them to pixels.
const LAYOUT: (f32, f32) = (1024.0, 1024.0 * PIXELS.1 as f32 / PIXELS.0 as f32);
pub const RADIUS_M: f32 = 1.2;
pub const ARC_M: f32 = 1.1;
pub const ASPECT: f32 = PIXELS.0 as f32 / PIXELS.1 as f32;
pub const CENTRAL_ANGLE: f32 = ARC_M / RADIUS_M;
const HEIGHT_M: f32 = ARC_M / ASPECT;
const BELOW_EYES_M: f32 = 0.1;
/// Lower while a photo or a movie is on the screen behind the panel, so it hides less of it.
const BELOW_SCREEN_M: f32 = 0.42;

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
const DISABLED: Rgba = [30, 33, 40, 255];
const DISABLED_INK: Rgba = [80, 86, 98, 255];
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
    /// The next (1) or the previous (-1) of the music's visualizers.
    Visualizer(i8),
    /// The screen as the wearer now wants it.
    Screen(View),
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
    Files,
    /// Only while something plays.
    Playing,
    Settings,
    /// A movie's tracks, under the Playing tab.
    Tracks,
    /// A movie's quality, under the Playing tab.
    Quality,
}

impl Page {
    /// The tab lit for the page.
    fn tab(self) -> Page {
        match self {
            Page::Tracks | Page::Quality => Page::Playing,
            page => page,
        }
    }
}

const PAGES: [(Page, &str); 4] = [
    (Page::Library, "Library"),
    (Page::Files, "Files"),
    (Page::Playing, "Playing"),
    (Page::Settings, "Settings"),
];

/// The playing media's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    Previous,
    Back,
    PlayPause,
    Forward,
    Next,
    Stop,
    Visualizer,
}

/// What the pointer is on. Tiles and stop buttons carry the app's index in the library; entries
/// their index in the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Tab(Page),
    Setting(Item),
    Tile(usize),
    Stop(usize),
    Previous,
    Next,
    Entry(usize),
    Up,
    ClosePhoto,
    FilesPrevious,
    FilesNext,
    Transport(Transport),
    Progress,
    Screen(controls::Control),
    /// The Playing page's pills to the movie's pages.
    OpenTracks,
    OpenQuality,
    Track(tracks::Hit),
    Quality(quality::Choice),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub connected: bool,
    pub video: Option<(u32, u32)>,
    pub passthrough: bool,
    /// Whether the headset's compositor sharpens the stream and the screen; `None` where it cannot.
    pub sharpening: Option<bool>,
    pub route: Option<Route>,
    /// A Mac on the Wi-Fi refused this headset, which it has not paired.
    pub unpaired: bool,
    /// A photo or a movie is on the screen.
    pub screen: bool,
    /// The music's visualizer, in [`crate::media::VISUALIZERS`].
    pub visualizer: usize,
    /// How large and how curved the screen is, and what is around it.
    pub view: View,
    /// The screen can curve: the runtime has cylinder layers.
    pub curves: bool,
    /// The system the linked computer said it runs; `None` until it says, and while unlinked.
    pub host: Option<HostSystem>,
}

impl Status {
    /// The linked computer as the wearer is told of it, by the system it runs.
    pub fn computer(&self) -> &'static str {
        computer(self.host)
    }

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
    /// For [`Media::act`].
    pub media: Option<Intent>,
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
    media: u64,
    /// The movie's health, while the Quality page shows it.
    health: u64,
    /// The playing media's position on show, in whole seconds.
    second: i64,
    track_pages: [usize; 2],
}

/// A thumbstick axis as steps: one when pushed, then more while it is held.
#[derive(Default)]
struct Repeater {
    held: i8,
    next: Option<Instant>,
}

impl Repeater {
    fn step(&mut self, value: f32, now: Instant) -> i8 {
        let direction = if value > STICK_PUSHED {
            1
        } else if value < -STICK_PUSHED {
            -1
        } else if value.abs() < STICK_RELEASED {
            0
        } else {
            self.held
        };
        if direction == 0 {
            *self = Self::default();
            return 0;
        }
        if direction != self.held {
            self.held = direction;
            self.next = Some(now + REPEAT_AFTER);
            return direction;
        }
        match self.next {
            Some(at) if now >= at => {
                self.next = Some(at + REPEAT_EVERY);
                direction
            }
            _ => 0,
        }
    }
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
    /// The screen is behind the panel, which opens lower.
    low: bool,
    page: Page,
    library: Arc<Library>,
    /// The library page shown.
    shelf: usize,
    /// The Tracks page's page of sounds and of subtitles.
    track_pages: [usize; 2],
    pending: Option<Pending>,
    /// Notices up to this one have been read.
    dismissed: u64,
    pointer: usize,
    /// In layout units.
    cursor: Option<(f32, f32)>,
    beam: Option<Beam>,
    hover: Option<Target>,
    triggers: [bool; 2],
    /// Each hand's buttons at the last sample.
    buttons: [u32; 2],
    stick_x: Repeater,
    stick_y: Repeater,
    /// The playback at the last sample, and whether it is a movie.
    was_playing: Option<(u32, bool)>,
    /// A photo was on show at the last sample.
    was_viewing: bool,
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
            low: false,
            page: Page::default(),
            library: Arc::default(),
            shelf: 0,
            track_pages: [0; 2],
            pending: None,
            dismissed: 0,
            pointer: 1,
            cursor: None,
            beam: None,
            hover: None,
            triggers: [false; 2],
            buttons: [0; 2],
            stick_x: Repeater::default(),
            stick_y: Repeater::default(),
            was_playing: None,
            was_viewing: false,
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

    /// The Files page is on show, so the folder it shows is wanted.
    pub fn shows_files(&self) -> bool {
        self.panel.is_some() && self.page == Page::Files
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
        media: &Media,
        now: Instant,
    ) -> Outcome {
        let mut out = Outcome::default();
        self.low = status.screen;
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
        self.follow(media, head);

        let menu_down = controllers[LEFT].buttons & button::MENU != 0;
        controllers[LEFT].buttons &= !button::MENU;
        match (menu_down, self.pressed_at) {
            (true, None) => {
                self.pressed_at = Some(now);
                self.press_toggled = false;
            }
            (true, Some(at)) if !self.press_toggled && now - at >= HOLD => {
                self.press_toggled = true;
                self.toggle(head);
                out.buzz = Some(LEFT);
            }
            (false, Some(_)) => {
                self.pressed_at = None;
                if !self.press_toggled {
                    if self.panel.is_some() || status.video.is_none() {
                        self.toggle(head);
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
        let pressed = |bit: u32| {
            (0..2)
                .find(|&hand| controllers[hand].buttons & bit != 0 && self.buttons[hand] & bit == 0)
        };
        let (primary, secondary) = (pressed(button::PRIMARY), pressed(button::SECONDARY));
        self.buttons = controllers.each_ref().map(|c| c.buttons);
        let steer = |axis: usize| {
            controllers
                .iter()
                .filter(|c| c.active)
                .map(|c| c.thumbstick[axis])
                .fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a })
        };
        let (across, up) = (steer(0), steer(1));
        let (step_x, step_y) = (self.stick_x.step(across, now), self.stick_y.step(up, now));

        let Some(panel) = self.panel else {
            if status.video.is_none()
                && let Some(shortcut) = shortcut(
                    media,
                    primary.is_some(),
                    secondary.is_some(),
                    step_x,
                    step_y,
                    status.view,
                )
            {
                match shortcut {
                    Shortcut::Media(intent) => out.media = Some(intent),
                    Shortcut::Command(command) => out.command = Some(command),
                    Shortcut::Open => {
                        self.open(head);
                        self.page = Page::Playing;
                    }
                }
                out.buzz = Some(primary.or(secondary).unwrap_or(RIGHT));
                for c in controllers.iter_mut() {
                    c.buttons &= !(button::PRIMARY | button::SECONDARY);
                    c.thumbstick = [0.0; 2];
                }
            }
            return out;
        };
        if step_x != 0 {
            self.turn_page(step_x, media, &mut out);
        }
        if let Some(hand) = pulled.iter().position(|&p| p) {
            self.pointer = hand;
        }
        let aim = &controllers[self.pointer];
        let cast = aim.active.then(|| self.cast(&panel, &aim.aim)).flatten();
        self.cursor = cast
            .and_then(|(_, at)| at)
            .map(|(u, v)| (u * LAYOUT.0, v * LAYOUT.1));
        self.beam = aim.active.then(|| beam(&aim.aim, cast, head)).flatten();
        self.hover = self.cursor.and_then(|at| {
            let shown = (self.shelf, self.track_pages);
            target_at(self.page, &self.library, shown, media, at)
        });
        if pulled[self.pointer]
            && let Some(target) = self.hover
        {
            out.buzz = Some(self.pointer);
            self.choose(target, media, status, now, &mut out);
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

    fn toggle(&mut self, head: &Pose) {
        if self.panel.is_some() {
            self.close();
        } else {
            self.open(head);
        }
    }

    /// Follows what the media did since the last sample: a photo or a movie takes the panel
    /// away, the music's page comes up when the wearer starts a song, and once the screen is
    /// empty again the files come back.
    fn follow(&mut self, media: &Media, head: &Pose) {
        let playing = media.playback().map(|p| (p.session, p.is_movie()));
        let viewing = media.viewer().is_some();
        let started = playing.is_some() && playing.map(|p| p.0) != self.was_playing.map(|p| p.0);
        if (viewing && !self.was_viewing) || (started && playing.is_some_and(|p| p.1)) {
            self.close();
        }
        let music_was = self.was_playing.is_some_and(|p| !p.1);
        if started && playing.is_some_and(|p| !p.1) && !music_was && self.panel.is_some() {
            self.page = Page::Playing;
        }
        if self.page.tab() == Page::Playing && playing.is_none() {
            self.page = Page::Files;
        }
        if self.page.tab() == Page::Playing && playing.is_some_and(|p| !p.1) {
            self.page = Page::Playing;
        }
        if started {
            self.track_pages = [0; 2];
        }
        let screen_was = self.was_viewing || self.was_playing.is_some_and(|p| p.1);
        let screen_is = viewing || playing.is_some_and(|p| p.1);
        if screen_was && !screen_is && self.panel.is_none() {
            self.open(head);
            self.page = Page::Files;
        }
        self.was_playing = playing;
        self.was_viewing = viewing;
    }

    fn turn_page(&mut self, step: i8, media: &Media, out: &mut Outcome) {
        match self.page {
            Page::Library => {
                let last = pages(self.library.apps.len()) - 1;
                self.shelf = self.shelf.saturating_add_signed(step.into()).min(last);
            }
            Page::Files => {
                let page = media.page().saturating_add_signed(step.into());
                if page != media.page() && page < media.pages() {
                    out.media = Some(Intent::Page(page));
                }
            }
            Page::Playing | Page::Settings | Page::Tracks | Page::Quality => {}
        }
    }

    fn choose(
        &mut self,
        target: Target,
        media: &Media,
        status: &Status,
        now: Instant,
        out: &mut Outcome,
    ) {
        match target {
            Target::Screen(control) => out.command = controls::command(control, status),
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
            Target::Entry(index) => out.media = Some(Intent::Open(index)),
            Target::Up => out.media = Some(Intent::Up),
            Target::ClosePhoto => out.media = Some(Intent::ClosePhoto),
            Target::FilesPrevious => self.turn_page(-1, media, out),
            Target::FilesNext => self.turn_page(1, media, out),
            Target::Transport(Transport::Visualizer) => out.command = Some(Command::Visualizer(1)),
            Target::Transport(transport) => out.media = playing::intent(transport, media),
            Target::Quality(quality::Choice::Done) => self.page = Page::Playing,
            Target::Progress => {
                if let Some((x, _)) = self.cursor {
                    out.media = Some(Intent::SeekTo(playing::share_at(x)));
                }
            }
            Target::OpenTracks => self.page = Page::Tracks,
            Target::OpenQuality => self.page = Page::Quality,
            Target::Track(tracks::Hit::Page(column, step)) => {
                let Some(playback) = media.playback() else {
                    return;
                };
                let i = match column {
                    tracks::Column::Sound => 0,
                    tracks::Column::Subtitles => 1,
                };
                let last = tracks::pages(playback, column) - 1;
                self.track_pages[i] = self.track_pages[i]
                    .saturating_add_signed(step.into())
                    .min(last);
            }
            Target::Track(hit) => out.media = tracks::intent(hit, media),
            Target::Quality(choice) => out.media = quality::intent(choice, media),
        }
    }

    fn notice(&self) -> Option<&Notice> {
        self.library
            .notice
            .as_ref()
            .filter(|n| n.seq > self.dismissed)
    }

    /// Repaints the canvas if anything visible changed; `true` when it did.
    pub fn redraw(&mut self, status: Status, media: &Media, now: ClientTime) -> bool {
        let second = match (self.page, media.playback()) {
            (Page::Playing, Some(playback)) => playback.position_us(now) / 1_000_000,
            _ => 0,
        };
        // Redrawn only when what it shows changes: rasterising every frame stalls the frame loop.
        let shown = Shown {
            hover: self.hover,
            status,
            page: self.page,
            shelf: self.shelf,
            revision: self.library.revision,
            pending: self.pending.map(|p| p.request),
            notice: self.notice().map(|n| n.seq),
            media: media.revision(),
            health: match self.page {
                Page::Quality => media.health_revision(),
                _ => 0,
            },
            second,
            track_pages: self.track_pages,
        };
        if self.drawn == Some(shown) {
            return false;
        }
        self.drawn = Some(shown);
        let (w, h) = LAYOUT;
        let notice = self.notice().cloned();
        let library = &*self.library;
        let playing = media.playback().is_some();
        let c = &mut self.canvas;
        c.clear();
        c.rounded_rect(0.0, 0.0, w, h, 28.0, BACKGROUND);
        c.text(MARGIN, 84.0, 46.0, "OpenLoop", WHITE);
        let route = status.route.map_or(String::new(), |r| format!(" · {r}"));
        let computer = status.computer();
        let status_line = match status {
            Status {
                connected: false,
                unpaired: true,
                ..
            } => format!("Waiting for {computer} · not paired for Wi-Fi"),
            Status {
                connected: false, ..
            } => format!("Waiting for {computer}"),
            Status {
                video: Some((vw, vh)),
                ..
            } => format!("Streaming from {computer} · {vw}×{vh}{route}"),
            Status { video: None, .. } => format!("Connected to {computer}{route}"),
        };
        c.text_fit(MARGIN, 122.0, 24.0, 540.0, &status_line, MUTED);
        for (page, label) in PAGES {
            let Some((x, y, bw, bh)) = tab_rect(page, playing) else {
                continue;
            };
            let fill = match (
                self.hover == Some(Target::Tab(page)),
                self.page.tab() == page,
            ) {
                (true, _) => HOVER,
                (false, true) => [64, 72, 88, 255],
                (false, false) => [34, 38, 46, 255],
            };
            c.rounded_rect(x, y, bw, bh, 30.0, fill);
            let ink = if self.page.tab() == page {
                WHITE
            } else {
                MUTED
            };
            c.text_centred(x + bw / 2.0, y + 40.0, 26.0, bw - 24.0, label, ink);
        }
        let hint = match self.page {
            Page::Settings => {
                draw_settings(c, self.hover, &status);
                match self.hover {
                    Some(Target::Screen(control)) => Some(controls::hint(control, &status)),
                    _ => None,
                }
            }
            Page::Library => {
                let pending = self.pending.map(|p| p.request);
                draw_library(c, library, &status, self.shelf, self.hover, pending);
                self.hover.and_then(|t| hint(library, &status, t))
            }
            Page::Files => {
                files::draw(c, media, &status, self.hover);
                self.hover.and_then(|t| files::hint(media, t))
            }
            Page::Playing => {
                playing::draw(c, media, &status, self.hover, now);
                self.hover.and_then(|t| playing::hint(media, &status, t))
            }
            Page::Tracks => {
                tracks::draw(c, media, self.track_pages, self.hover);
                self.hover.and_then(|t| tracks::hint(media, t))
            }
            Page::Quality => {
                quality::draw(c, media, &status, self.hover);
                match self.hover {
                    Some(Target::Quality(choice)) => Some(quality::hint(choice, &status)),
                    _ => None,
                }
            }
        };
        let paged = match self.page {
            Page::Library => pages(library.apps.len()) > 1,
            Page::Files => media.pages() > 1,
            Page::Playing | Page::Settings | Page::Tracks | Page::Quality => false,
        };
        let room = if paged { 700.0 } else { CONTENT_W };
        let media_note = media
            .note()
            .filter(|_| matches!(self.page, Page::Files | Page::Tracks));
        match (&notice, hint, media_note) {
            (Some(notice), _, _) if self.page == Page::Library => {
                let computer = capitalised(status.computer());
                let name = library
                    .app(notice.id)
                    .map_or(computer.as_str(), |a| a.name.as_str());
                let line = format!("{name}: {}", notice.text);
                c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, &line, NOTICE);
            }
            (_, _, Some(note)) => {
                c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, &note.text, NOTICE)
            }
            (_, Some(hint), _) => c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, &hint, MUTED),
            _ => {
                let movie = media.playback().is_some_and(|p| p.is_movie());
                let line = match self.page {
                    Page::Playing if movie => {
                        "With the menu closed, A pauses, the thumbstick skips and up or down sizes \
                         the screen"
                    }
                    Page::Playing => "With the menu closed, A pauses and the thumbstick skips",
                    _ => "Point and pull the trigger to choose  ·  hold Menu to close",
                };
                c.text_fit(MARGIN, FOOTER_BASELINE, 22.0, room, line, MUTED);
            }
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
        let below = if self.low {
            BELOW_SCREEN_M
        } else {
            BELOW_EYES_M
        };
        let mut centre = Vec3::from_array(head.position) - Vec3::Y * below;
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

/// What the buttons and thumbsticks do with the menu closed and nothing streaming.
#[derive(Debug, PartialEq)]
enum Shortcut {
    Media(Intent),
    Command(Command),
    /// The panel, on the playing media's page.
    Open,
}

/// A photo on show steps with the thumbstick and closes with B or Y. What plays pauses and
/// resumes with A or X, and B or Y brings its page up; the thumbstick skips back and forth in a
/// movie and between songs, and up and down it changes the music's visualizer. Up and down make
/// the screen of a photo or a movie larger and smaller.
fn shortcut(
    media: &Media,
    primary: bool,
    secondary: bool,
    across: i8,
    up: i8,
    view: View,
) -> Option<Shortcut> {
    if media.viewer().is_some() {
        return match (secondary, across, up) {
            (true, _, _) => Some(Shortcut::Media(Intent::ClosePhoto)),
            (false, 0, 0) => None,
            (false, 0, up) => controls::resized(view, up).map(Shortcut::Command),
            (false, step, _) => Some(Shortcut::Media(Intent::Photo(step.into()))),
        };
    }
    let playback = media.playback()?;
    if primary {
        let control = if playback.paused() {
            MediaControl::Resume
        } else {
            MediaControl::Pause
        };
        return Some(Shortcut::Media(Intent::Control(control)));
    }
    if secondary {
        return Some(Shortcut::Open);
    }
    match (across, up, playback.is_movie()) {
        (0, 0, _) => None,
        (0, up, true) => controls::resized(view, up).map(Shortcut::Command),
        (0, up, false) => Some(Shortcut::Command(Command::Visualizer(up))),
        (step, _, true) => Some(Shortcut::Media(Intent::Skip(i64::from(step) * SKIP_US))),
        (step, _, false) if step > 0 => Some(Shortcut::Media(Intent::Control(MediaControl::Next))),
        (_, _, false) => Some(Shortcut::Media(Intent::Control(MediaControl::Previous))),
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

fn contains((x, y, w, h): Rect, (px, py): (f32, f32)) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// The tab for `page`, right-aligned with the others on show; none for Playing while nothing
/// plays.
fn tab_rect(page: Page, playing: bool) -> Option<Rect> {
    let shown = |p: &Page| playing || *p != Page::Playing;
    let count = PAGES.iter().filter(|(p, _)| shown(p)).count() as f32;
    let index = PAGES
        .iter()
        .filter(|(p, _)| shown(p))
        .position(|(p, _)| *p == page)? as f32;
    let (w, gap) = if count > 3.0 {
        (138.0, 10.0)
    } else {
        (150.0, 12.0)
    };
    let left = LAYOUT.0 - MARGIN - count * w - (count - 1.0) * gap;
    Some((left + index * (w + gap), 36.0, w, 60.0))
}

const SETTINGS_GAP: f32 = 24.0;

fn settings_row(row: f32) -> f32 {
    CONTENT_TOP + 6.0 + row * 104.0
}

/// Two to a row: the view and the menu, the two switches; the screen's controls below.
fn button_rect(item: Item) -> Rect {
    let half = (CONTENT_W - SETTINGS_GAP) / 2.0;
    let right = MARGIN + half + SETTINGS_GAP;
    match item {
        Item::Recenter => (MARGIN, settings_row(0.0), half, 88.0),
        Item::Close => (right, settings_row(0.0), half, 88.0),
        Item::Passthrough => (MARGIN, settings_row(1.0), half, 88.0),
        Item::Sharpening => (right, settings_row(1.0), half, 88.0),
    }
}

fn settings_strip() -> controls::Strip {
    let third = (CONTENT_W - 2.0 * SETTINGS_GAP) / 3.0;
    let at = |i: f32| {
        (
            MARGIN + i * (third + SETTINGS_GAP),
            settings_row(2.0),
            third,
            88.0,
        )
    };
    controls::Strip {
        size: at(0.0),
        curve: at(1.0),
        theatre: at(2.0),
        radius: 22.0,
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

fn target_at(
    page: Page,
    library: &Library,
    (shelf, track_pages): (usize, [usize; 2]),
    media: &Media,
    at: (f32, f32),
) -> Option<Target> {
    let playing = media.playback().is_some();
    if let Some((page, _)) = PAGES
        .iter()
        .find(|(p, _)| tab_rect(*p, playing).is_some_and(|r| contains(r, at)))
    {
        return Some(Target::Tab(*page));
    }
    match page {
        Page::Settings => ITEMS
            .iter()
            .find(|(item, _)| contains(button_rect(*item), at))
            .map(|(item, _)| Target::Setting(*item))
            .or_else(|| settings_strip().target_at(at)),
        Page::Files => files::target_at(media, at),
        Page::Playing => playing::target_at(media, at),
        Page::Tracks => tracks::target_at(media, track_pages, at),
        Page::Quality => quality::target_at(at),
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

/// What the wearer is told a computer running `host` is: one the protocol names gets its own
/// name, any other, or one not yet heard from, is "the computer".
pub fn computer(host: Option<HostSystem>) -> &'static str {
    match host {
        Some(HostSystem::MacOs) => "the Mac",
        Some(HostSystem::Linux) => "the Linux PC",
        Some(HostSystem::Windows) => "the Windows PC",
        Some(HostSystem::Other(_)) | None => "the computer",
    }
}

/// `text` with a capital first letter, to start a sentence.
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What choosing `target` would do, for the footer.
fn hint(library: &Library, status: &Status, target: Target) -> Option<String> {
    let app = |i: usize| library.apps.get(i);
    let computer = status.computer();
    match target {
        Target::Tile(i) => app(i).map(|a| match (a.running, a.in_front) {
            (_, true) => format!("{} is on show  ·  pull to close the menu", a.name),
            (true, false) => format!("Show {}", a.name),
            (false, false) => format!("Start {} on {computer}", a.name),
        }),
        Target::Stop(i) => app(i).map(|a| format!("Stop {} on {computer}", a.name)),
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
    settings_strip().draw(c, status, hover, 28.0);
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
        let computer = status.computer();
        let (title, detail) = if status.connected {
            (
                "No apps in the library".to_owned(),
                format!("Add apps in OpenLoop on {computer}"),
            )
        } else if status.unpaired {
            (
                format!("Pair this headset with {computer}"),
                format!("Link it up over USB once, or run openloopd wifi pair on {computer}"),
            )
        } else {
            (
                format!("Waiting for {computer}"),
                "Its apps appear here once it connects".to_owned(),
            )
        };
        c.text_centred(centre, 300.0, 34.0, CONTENT_W, &title, WHITE);
        c.text_centred(centre, 344.0, 24.0, CONTENT_W, &detail, MUTED);
        return;
    }
    for (slot, (index, app)) in on_page(library, shelf).enumerate() {
        let pending = pending.filter(|r| r.id() == app.id);
        draw_tile(c, tile_rect(slot), app, hover, index, pending);
    }
    let pager = Pager {
        page: shelf,
        pages: pages(library.apps.len()),
        previous: Target::Previous,
        next: Target::Next,
    };
    pager.draw(c, hover);
}

/// The page turners under a grid, and which page is on show.
struct Pager {
    page: usize,
    pages: usize,
    previous: Target,
    next: Target,
}

impl Pager {
    fn draw(&self, c: &mut Canvas, hover: Option<Target>) {
        if self.pages <= 1 {
            return;
        }
        let turners = [
            (false, self.previous, self.page > 0),
            (true, self.next, self.page + 1 < self.pages),
        ];
        for (next, target, enabled) in turners {
            let (x, y, w, h) = pager_rect(next);
            let fill = match (enabled, hover == Some(target)) {
                (true, true) => HOVER,
                (true, false) => BUTTON,
                (false, _) => DISABLED,
            };
            c.rounded_rect(x, y, w, h, 22.0, fill);
            let ink = if enabled { WHITE } else { DISABLED_INK };
            chevron(c, (x + w / 2.0, y + h / 2.0), 11.0, next, ink);
        }
        let label = format!("{} / {}", self.page + 1, self.pages);
        let between = (pager_rect(false).0 + 64.0 + pager_rect(true).0) / 2.0;
        c.text_centred(between, FOOTER_BASELINE, 20.0, 84.0, &label, MUTED);
    }
}

/// A chevron `size` tall pointing right or left, centred on `at`.
fn chevron(c: &mut Canvas, (x, y): (f32, f32), size: f32, right: bool, ink: Rgba) {
    let (tip, back) = if right {
        (x + size * 0.45, x - size * 0.45)
    } else {
        (x - size * 0.45, x + size * 0.45)
    };
    c.segment((back, y - size), (tip, y), 5.0, ink);
    c.segment((tip, y), (back, y + size), 5.0, ink);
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
    use crate::media::VISUALIZERS;
    use crate::pictures::Picture;
    use crate::ui::tests::host_font;
    use openloop_protocol::{
        MediaClock, MediaEntry, MediaKind, MediaListing, MediaStarted, MediaVideoFormat, VideoCodec,
    };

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
            screen: false,
            visualizer: 0,
            view: View::default(),
            curves: true,
            host: None,
        }
    }

    #[test]
    fn the_computer_is_named_by_the_system_it_said_it_runs() {
        let mut linked = status(true, None);
        assert_eq!(linked.computer(), "the computer", "until it says");
        for (system, name) in [
            (HostSystem::MacOs, "the Mac"),
            (HostSystem::Linux, "the Linux PC"),
            (HostSystem::Windows, "the Windows PC"),
            (HostSystem::from_code(9), "the computer"),
        ] {
            linked.host = Some(system);
            assert_eq!(linked.computer(), name, "{system:?}");
        }
        assert_eq!(capitalised("the Linux PC"), "The Linux PC");
        assert_eq!(capitalised(""), "");
        linked.host = Some(HostSystem::Linux);
        assert_eq!(
            quality::hint(quality::Choice::Resolution(0), &linked),
            "The Linux PC sends the movie as it is, and less when the link or the headset falls \
             behind"
        );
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
        m.input(
            &mut controllers,
            &HEAD,
            status,
            &Media::default(),
            Instant::now(),
        )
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
        let media = Media::default();
        let at = |shelf, point| target_at(Page::Library, &lib, (shelf, [0; 2]), &media, point);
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
        let media = Media::default();
        let at = |point| target_at(Page::Library, &lib, (0, [0; 2]), &media, point);
        let on_stop = |slot| centre(stop_rect(tile_rect(slot)));
        assert_eq!(at(on_stop(0)), Some(Target::Stop(0)));
        assert_eq!(at(on_stop(1)), Some(Target::Tile(1)));
        assert_eq!(at(centre(tile_rect(0))), Some(Target::Tile(0)));
    }

    #[test]
    fn tabs_and_settings_are_hit_on_their_page() {
        let lib = library(vec![]);
        let media = Media::default();
        let settings = centre(tab_rect(Page::Settings, false).unwrap());
        assert_eq!(
            target_at(Page::Library, &lib, (0, [0; 2]), &media, settings),
            Some(Target::Tab(Page::Settings))
        );
        assert_eq!(
            target_at(
                Page::Settings,
                &lib,
                (0, [0; 2]),
                &media,
                centre(button_rect(Item::Recenter))
            ),
            Some(Target::Setting(Item::Recenter))
        );
        assert_eq!(
            target_at(Page::Library, &lib, (0, [0; 2]), &media, (4.0, 4.0)),
            None
        );
        assert_eq!(
            tab_rect(Page::Playing, false),
            None,
            "only while something plays"
        );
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
            m.choose(
                target,
                &Media::default(),
                &status(true, None),
                now,
                &mut out,
            );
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
        m.choose(
            Target::Tile(0),
            &Media::default(),
            &status(true, None),
            Instant::now(),
            &mut Outcome::default(),
        );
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
        m.choose(
            Target::Stop(0),
            &Media::default(),
            &status(true, None),
            Instant::now(),
            &mut Outcome::default(),
        );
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
        m.choose(
            Target::Tile(0),
            &Media::default(),
            &status(true, None),
            Instant::now(),
            &mut Outcome::default(),
        );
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
        m.choose(
            Target::Tile(0),
            &Media::default(),
            &status(true, None),
            Instant::now(),
            &mut Outcome::default(),
        );
        assert!(m.notice().is_none(), "read once the wearer tries again");
    }

    #[test]
    fn a_pending_launch_gives_up_after_a_while() {
        let mut m = menu();
        m.set_library(library(vec![app(1, "Kenbu", false, false)]));
        let start = Instant::now();
        m.choose(
            Target::Tile(0),
            &Media::default(),
            &status(true, None),
            start,
            &mut Outcome::default(),
        );
        let mut controllers = [ControllerState::default(); 2];
        let s = status(true, Some((1, 1)));
        m.input(
            &mut controllers,
            &HEAD,
            &s,
            &Media::default(),
            start + PENDING_FOR,
        );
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
        let media = Media::default();
        m.input(
            &mut controllers.clone(),
            &HEAD,
            &closed,
            &media,
            Instant::now(),
        );
        let out = m.input(
            &mut controllers,
            &HEAD,
            &status(true, None),
            &media,
            Instant::now(),
        );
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
        let s = status(true, None);
        m.input(
            &mut controllers,
            &HEAD,
            &s,
            &Media::default(),
            Instant::now(),
        );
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
        let media = Media::default();
        assert!(m.redraw(s, &media, ClientTime(0)));
        assert!(!m.redraw(s, &media, ClientTime(0)));
        m.set_library(library(vec![app(1, "A", false, false)]));
        assert!(m.redraw(s, &media, ClientTime(0)));
        assert!(!m.redraw(s, &media, ClientTime(0)));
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

    fn entry(name: &str, kind: MediaKind) -> MediaEntry {
        MediaEntry {
            name: name.into(),
            path: format!("/home/me/{name}"),
            kind,
            size: 0,
        }
    }

    fn folder(entries: Vec<MediaEntry>) -> Media {
        Media::showing(MediaListing {
            request: 1,
            path: "/home/me".into(),
            title: "me".into(),
            parent: String::new(),
            entries,
            note: String::new(),
        })
    }

    fn playing(session: u32, movie: bool) -> MediaStarted {
        MediaStarted {
            session,
            path: "/home/me/x".into(),
            title: if movie { "A Film" } else { "A Song" }.into(),
            artist: "Someone".into(),
            album: "Something".into(),
            duration_ms: 225_000,
            video: movie.then(|| MediaVideoFormat {
                codec: VideoCodec::Hevc,
                width: 3840,
                height: 2160,
                config: Vec::new(),
            }),
            track: 2,
            tracks: if movie { 0 } else { 9 },
            ..MediaStarted::default()
        }
    }

    fn run(
        m: &mut Menu,
        media: &Media,
        controllers: &mut [ControllerState; 2],
        at: Instant,
    ) -> Outcome {
        m.input(controllers, &HEAD, &status(true, None), media, at)
    }

    /// A Menu open on `page` and settled, with what `media` holds.
    fn settled(page: Page, media: &Media) -> Menu {
        let mut m = menu();
        run(
            &mut m,
            media,
            &mut [ControllerState::default(); 2],
            Instant::now(),
        );
        m.page = page;
        m
    }

    #[test]
    fn the_files_grid_fits_and_its_tiles_are_the_entries() {
        for slot in 0..crate::media::PER_PAGE {
            let (x, y, w, h) = files::tile_rect(slot);
            assert!(x >= MARGIN - 0.01 && x + w <= LAYOUT.0 - MARGIN + 0.01);
            let (_, up_y, _, up_h) = files::up_rect();
            assert!(y >= up_y + up_h && y + h <= pager_rect(false).1);
        }
        let media = folder(
            (0..12)
                .map(|i| entry(&format!("{i}.jpg"), MediaKind::Image))
                .collect(),
        );
        let lib = library(vec![]);
        let at = |point| target_at(Page::Files, &lib, (0, [0; 2]), &media, point);
        assert_eq!(at(centre(files::tile_rect(0))), Some(Target::Entry(0)));
        assert_eq!(at(centre(files::tile_rect(9))), Some(Target::Entry(9)));
        assert_eq!(at(centre(files::up_rect())), Some(Target::Up));
        assert_eq!(at(centre(pager_rect(true))), Some(Target::FilesNext));
        assert_eq!(at(centre(pager_rect(false))), None, "on the first page");
        assert_eq!(
            at(centre(files::close_photo_rect())),
            None,
            "no photo on show"
        );
        let tab = centre(tab_rect(Page::Files, false).unwrap());
        assert_eq!(at(tab), Some(Target::Tab(Page::Files)));
    }

    #[test]
    fn the_thumbstick_turns_pages_once_then_again_while_held() {
        let media = folder(
            (0..35)
                .map(|i| entry(&format!("{i}"), MediaKind::Folder))
                .collect(),
        );
        let mut m = settled(Page::Files, &media);
        let mut stick = [ControllerState::default(); 2];
        stick[1].active = true;
        stick[1].thumbstick = [1.0, 0.0];
        let t0 = Instant::now();
        let out = run(&mut m, &media, &mut stick.clone(), t0);
        assert_eq!(out.media, Some(Intent::Page(1)));
        let held = run(
            &mut m,
            &media,
            &mut stick.clone(),
            t0 + Duration::from_millis(100),
        );
        assert_eq!(held.media, None);
        let again = run(&mut m, &media, &mut stick.clone(), t0 + REPEAT_AFTER);
        assert_eq!(
            again.media,
            Some(Intent::Page(1)),
            "media has not turned yet"
        );
        stick[1].thumbstick = [-1.0, 0.0];
        let back = run(&mut m, &media, &mut stick, t0 + REPEAT_AFTER * 2);
        assert_eq!(back.media, None, "nothing before the first page");
    }

    #[test]
    fn a_stick_repeats_after_a_pause_and_lets_go_below_the_release() {
        let mut r = Repeater::default();
        let t0 = Instant::now();
        assert_eq!(r.step(0.9, t0), 1);
        assert_eq!(r.step(0.6, t0), 0, "held between release and push");
        assert_eq!(r.step(0.9, t0 + REPEAT_AFTER), 1);
        assert_eq!(r.step(0.9, t0 + REPEAT_AFTER + REPEAT_EVERY / 2), 0);
        assert_eq!(r.step(0.9, t0 + REPEAT_AFTER + REPEAT_EVERY), 1);
        assert_eq!(r.step(0.1, t0 + REPEAT_AFTER * 3), 0);
        assert_eq!(r.step(-0.9, t0 + REPEAT_AFTER * 3), -1);
    }

    #[test]
    fn a_short_press_opens_and_closes_the_menu_while_nothing_streams() {
        let media = Media::default();
        let mut m = settled(Page::Library, &media);
        m.close();
        let t0 = Instant::now();
        let press = |m: &mut Menu, video, at: Instant| {
            let s = status(true, video);
            let mut down = [ControllerState::default(); 2];
            down[LEFT].buttons = button::MENU;
            m.input(&mut down, &HEAD, &s, &media, at);
            let mut up = [ControllerState::default(); 2];
            m.input(&mut up, &HEAD, &s, &media, at + Duration::from_millis(100));
            up
        };
        press(&mut m, None, t0);
        assert!(m.panel.is_some());
        press(&mut m, None, t0 + HOLD);
        assert!(m.panel.is_none());
        let seen = press(&mut m, Some((10, 10)), t0 + HOLD * 2);
        assert!(m.panel.is_none(), "a streaming app gets the press");
        assert_eq!(seen[LEFT].buttons & button::MENU, button::MENU);
    }

    #[test]
    fn with_the_menu_closed_the_buttons_step_photos_and_play_media() {
        let mut media = folder(vec![
            entry("a.jpg", MediaKind::Image),
            entry("b.jpg", MediaKind::Image),
        ]);
        let short = |media: &Media, a, b, x, y| shortcut(media, a, b, x, y, View::default());
        assert_eq!(short(&media, true, true, 1, 1), None, "nothing on show");
        let (now, at) = (ClientTime(0), Instant::now());
        media.act(Intent::Open(0), now, at);
        assert_eq!(
            short(&media, false, false, 1, 0),
            Some(Shortcut::Media(Intent::Photo(1)))
        );
        assert_eq!(
            short(&media, false, true, 0, 0),
            Some(Shortcut::Media(Intent::ClosePhoto))
        );
        let smaller = Shortcut::Command(Command::Screen(View::default().resized(-1)));
        assert_eq!(short(&media, false, false, 0, -1), Some(smaller));
        media.started(playing(1, true), at);
        let pause = Shortcut::Media(Intent::Control(MediaControl::Pause));
        assert_eq!(short(&media, true, false, 0, 0), Some(pause));
        assert_eq!(
            short(&media, false, false, -1, 0),
            Some(Shortcut::Media(Intent::Skip(-SKIP_US)))
        );
        let larger = Shortcut::Command(Command::Screen(View::default().resized(1)));
        assert_eq!(
            short(&media, false, false, 0, 1),
            Some(larger),
            "a movie's screen grows, as it has no visualizer"
        );
        let largest = View::default().resized(9);
        assert_eq!(shortcut(&media, false, false, 0, 1, largest), None);
        assert_eq!(short(&media, false, true, 0, 0), Some(Shortcut::Open));
        media.clocked(MediaClock {
            session: 1,
            paused: true,
            ..MediaClock::default()
        });
        let resume = Shortcut::Media(Intent::Control(MediaControl::Resume));
        assert_eq!(short(&media, true, false, 0, 0), Some(resume));
        media.started(playing(2, false), at);
        let next = Shortcut::Media(Intent::Control(MediaControl::Next));
        assert_eq!(short(&media, false, false, 1, 0), Some(next));
        let previous = Shortcut::Media(Intent::Control(MediaControl::Previous));
        assert_eq!(short(&media, false, false, -1, 0), Some(previous));
        let visualizer = Shortcut::Command(Command::Visualizer(-1));
        assert_eq!(short(&media, false, false, 0, -1), Some(visualizer));
    }

    #[test]
    fn a_shortcut_is_kept_from_the_mac_and_ticks_the_hand() {
        let mut media = folder(vec![entry("a.jpg", MediaKind::Image)]);
        media.act(Intent::Open(0), ClientTime(0), Instant::now());
        let mut m = settled(Page::Files, &media);
        assert!(m.panel.is_none(), "a photo takes the panel away");
        let mut controllers = [ControllerState::default(); 2];
        controllers[RIGHT].active = true;
        controllers[RIGHT].buttons = button::SECONDARY;
        let out = run(&mut m, &media, &mut controllers, Instant::now());
        assert_eq!(out.media, Some(Intent::ClosePhoto));
        assert_eq!(out.buzz, Some(RIGHT));
        assert_eq!(controllers[RIGHT].buttons, 0);
        let again = run(&mut m, &media, &mut controllers.clone(), Instant::now());
        assert_eq!(again.media, None, "a held button acts once");
    }

    #[test]
    fn the_panel_makes_way_for_the_screen_and_comes_back_after() {
        let mut media = folder(vec![
            entry("a.jpg", MediaKind::Image),
            entry("film.mkv", MediaKind::Video),
            entry("song.mp3", MediaKind::Audio),
        ]);
        let mut m = settled(Page::Files, &media);
        let (now, at) = (ClientTime(0), Instant::now());
        let step = |m: &mut Menu, media: &Media| {
            run(
                m,
                media,
                &mut [ControllerState::default(); 2],
                Instant::now(),
            );
        };
        media.act(Intent::Open(0), now, at);
        step(&mut m, &media);
        assert!(m.panel.is_none(), "the photo");
        media.act(Intent::ClosePhoto, now, at);
        step(&mut m, &media);
        assert!(m.panel.is_some() && m.page == Page::Files);
        media.started(playing(1, true), at);
        step(&mut m, &media);
        assert!(m.panel.is_none(), "the movie");
        media.ended(1, String::new());
        step(&mut m, &media);
        assert!(m.panel.is_some() && m.page == Page::Files);
        media.started(playing(2, false), at);
        step(&mut m, &media);
        assert_eq!(m.page, Page::Playing, "a song chosen shows its page");
        m.page = Page::Files;
        media.started(playing(3, false), at);
        step(&mut m, &media);
        assert_eq!(
            m.page,
            Page::Files,
            "the next song leaves the wearer where they are"
        );
        m.page = Page::Playing;
        media.ended(3, String::new());
        step(&mut m, &media);
        assert_eq!(m.page, Page::Files);
        assert!(m.panel.is_some());
    }

    #[test]
    fn the_screen_is_sized_curved_and_put_in_a_theatre_from_the_menu() {
        let mut media = Media::default();
        let at = Instant::now();
        let lib = library(vec![]);
        let quarter = |(x, y, w, h): Rect, right: bool| {
            (x + w * if right { 0.75 } else { 0.25 }, y + h / 2.0)
        };
        let mut status = status(true, None);
        let mut m = settled(Page::Settings, &media);
        let choose = |m: &mut Menu, media: &Media, status: &Status, target| {
            let mut out = Outcome::default();
            m.choose(target, media, status, at, &mut out);
            out.command
        };
        for (page, strip) in [
            (Page::Settings, settings_strip()),
            (Page::Playing, playing::strip()),
        ] {
            if page == Page::Playing {
                media.started(playing(1, true), at);
            }
            let hit = |point| target_at(page, &lib, (0, [0; 2]), &media, point);
            let smaller = hit(quarter(strip.size, false)).unwrap();
            let larger = hit(quarter(strip.size, true)).unwrap();
            let curvier = hit(quarter(strip.curve, true)).unwrap();
            let theatre = hit(centre(strip.theatre)).unwrap();
            assert_eq!(smaller, Target::Screen(controls::Control::Smaller));
            let view = View::default();
            assert_eq!(
                choose(&mut m, &media, &status, larger),
                Some(Command::Screen(view.resized(1)))
            );
            assert_eq!(
                choose(&mut m, &media, &status, curvier),
                Some(Command::Screen(view.bent(1)))
            );
            assert_eq!(
                choose(&mut m, &media, &status, theatre),
                Some(Command::Screen(view.with_theatre(true)))
            );
            status.view = view.resized(-9);
            assert_eq!(
                choose(&mut m, &media, &status, smaller),
                None,
                "the smallest"
            );
            status.view = view;
            status.curves = false;
            assert_eq!(choose(&mut m, &media, &status, curvier), None, "flat only");
            let hint = controls::hint(controls::Control::Curvier, &status);
            assert!(hint.contains("only flat"), "{hint}");
            status.curves = true;
        }
        media.started(playing(2, false), at);
        let song = target_at(
            Page::Playing,
            &lib,
            (0, [0; 2]),
            &media,
            centre(playing::strip().size),
        );
        assert_eq!(song, None, "a song has no screen");
    }

    #[test]
    fn a_movies_tracks_are_chosen_from_their_page_under_the_playing_tab() {
        use openloop_protocol::{NO_TRACK, TrackChoice};
        let mut media = Media::default();
        let at = Instant::now();
        let lib = library(vec![]);
        media.started(playing(1, true), at);
        media.tracked(tracks::tests::tracks(1, 7));
        let mut m = settled(Page::Playing, &media);
        let hit = |page, pages, point| target_at(page, &lib, (0, pages), &media, point);
        let pill = hit(Page::Playing, [0; 2], centre(playing::TRACKS_PILL));
        assert_eq!(pill, Some(Target::OpenTracks));
        assert_eq!(
            hit(Page::Playing, [0; 2], centre(playing::QUALITY_PILL)),
            Some(Target::OpenQuality)
        );
        for (_, rect) in playing::buttons(true) {
            assert!(
                !overlaps(rect, playing::QUALITY_PILL) && !overlaps(rect, playing::TRACKS_PILL)
            );
        }
        assert!(!overlaps(playing::strip().theatre, playing::TRACKS_PILL));
        let status = status(true, None);
        let mut out = Outcome::default();
        m.choose(Target::OpenTracks, &media, &status, at, &mut out);
        assert_eq!(m.page, Page::Tracks);
        assert_eq!(Page::Tracks.tab(), Page::Playing);

        // Off, then the first subtitles; the second subtitles cannot be shown.
        let rows: Vec<Target> = (0..tracks::ROWS)
            .filter_map(|row| {
                let y = CONTENT_TOP + 44.0 + row as f32 * 52.0 + 20.0;
                hit(Page::Tracks, [0; 2], (LAYOUT.0 - MARGIN - 40.0, y))
            })
            .collect();
        assert_eq!(
            rows,
            [NO_TRACK, 3, 4, 5, 6].map(|id| Target::Track(tracks::Hit::Subtitle(id)))
        );
        let sound = hit(
            Page::Tracks,
            [0; 2],
            (MARGIN + 40.0, CONTENT_TOP + 44.0 + 52.0 + 20.0),
        );
        assert_eq!(sound, Some(Target::Track(tracks::Hit::Sound(2))));
        let choose = |m: &mut Menu, media: &Media, target| {
            let mut out = Outcome::default();
            m.choose(target, media, &status, at, &mut out);
            out.media
        };
        let chosen = TrackChoice {
            audio: 1,
            subtitle: 3,
            forced_only: true,
            ..TrackChoice::default()
        };
        assert_eq!(
            choose(&mut m, &media, Target::Track(tracks::Hit::Sound(2))),
            Some(Intent::Tracks(TrackChoice { audio: 2, ..chosen }))
        );
        assert_eq!(
            choose(&mut m, &media, Target::Track(tracks::Hit::Subtitle(3))),
            Some(Intent::Tracks(TrackChoice {
                forced_only: false,
                ..chosen
            })),
            "the same track by hand is shown whole"
        );
        assert_eq!(
            choose(&mut m, &media, Target::Track(tracks::Hit::Subtitle(4))),
            None
        );
        assert_eq!(
            choose(
                &mut m,
                &media,
                Target::Track(tracks::Hit::Subtitle(NO_TRACK))
            ),
            Some(Intent::Tracks(TrackChoice {
                subtitle: NO_TRACK,
                ..chosen
            }))
        );
        // Eight rows of subtitles make two pages.
        let next = Target::Track(tracks::Hit::Page(tracks::Column::Subtitles, 1));
        assert_eq!(choose(&mut m, &media, next), None);
        assert_eq!(m.track_pages, [0, 1]);
        choose(&mut m, &media, next);
        assert_eq!(m.track_pages, [0, 1], "no page past the last");

        assert!(m.redraw(status, &media, ClientTime(0)));
        m.page = Page::Quality;
        assert!(m.redraw(status, &media, ClientTime(0)));

        // The page goes when the movie does.
        media.ended(1, String::new());
        m.follow(&media, &HEAD);
        assert_eq!(m.page, Page::Files);
        assert!(m.redraw(status, &media, ClientTime(0)));
    }

    fn overlaps((ax, ay, aw, ah): Rect, (bx, by, bw, bh): Rect) -> bool {
        ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
    }

    #[test]
    fn the_playing_page_pauses_skips_and_seeks() {
        let mut media = Media::default();
        let at = Instant::now();
        media.started(playing(5, false), at);
        let lib = library(vec![]);
        let mut m = settled(Page::Playing, &media);
        let on = |transport| {
            playing::buttons(false)
                .into_iter()
                .find(|(t, _)| *t == transport)
                .map(|(_, rect)| centre(rect))
                .unwrap()
        };
        let hit = |point| target_at(Page::Playing, &lib, (0, [0; 2]), &media, point);
        assert_eq!(
            hit(on(Transport::PlayPause)),
            Some(Target::Transport(Transport::PlayPause))
        );
        let mut out = Outcome::default();
        m.choose(
            Target::Transport(Transport::PlayPause),
            &media,
            &status(true, None),
            at,
            &mut out,
        );
        assert_eq!(out.media, Some(Intent::Control(MediaControl::Pause)));
        let mut out = Outcome::default();
        m.choose(
            Target::Transport(Transport::Visualizer),
            &media,
            &status(true, None),
            at,
            &mut out,
        );
        assert_eq!(out.command, Some(Command::Visualizer(1)));
        let (x, y, w, h) = playing::PROGRESS;
        let quarter = (x + w / 4.0, y + h / 2.0);
        assert_eq!(hit(quarter), Some(Target::Progress));
        m.cursor = Some(quarter);
        let mut out = Outcome::default();
        m.choose(Target::Progress, &media, &status(true, None), at, &mut out);
        assert_eq!(out.media, Some(Intent::SeekTo(0.25)));
        assert!(tab_rect(Page::Playing, true).is_some());
        assert_eq!(playing::clock_text(3_725_000_000), "1:02:05");
        assert_eq!(playing::clock_text(65_000_000), "1:05");
        assert_eq!(VISUALIZERS.len(), 4);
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
            let font = host_font();
            let canvas = Canvas::with_font(PIXELS.0, PIXELS.1, PIXELS.0 as f32 / LAYOUT.0, font);
            let mut m = Menu::with_canvas(Shape::Curved, canvas);
            let s = set(&mut m);
            m.redraw(s, &Media::default(), ClientTime(0));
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
        let media = sample_media();
        let shoot_media = |name: &str, media: &Media, set: &dyn Fn(&mut Menu) -> Status| {
            let canvas =
                Canvas::with_font(PIXELS.0, PIXELS.1, PIXELS.0 as f32 / LAYOUT.0, host_font());
            let mut m = Menu::with_canvas(Shape::Curved, canvas);
            let s = set(&mut m);
            m.redraw(s, media, ClientTime(61_000_000_000));
            write_png(&dir.join(format!("{name}.png")), &m.canvas);
        };
        shoot_media("files", &media, &|m| {
            m.page = Page::Files;
            m.hover = Some(Target::Entry(4));
            status(true, None)
        });
        let mut viewing = sample_media();
        viewing.act(Intent::Open(3), ClientTime(0), Instant::now());
        viewing.act(Intent::Page(1), ClientTime(0), Instant::now());
        shoot_media("files-photo-page-2", &viewing, &|m| {
            m.page = Page::Files;
            m.hover = Some(Target::ClosePhoto);
            Status {
                screen: true,
                ..status(true, None)
            }
        });
        shoot_media("files-empty", &folder(Vec::new()), &|m| {
            m.page = Page::Files;
            m.hover = Some(Target::Up);
            status(true, None)
        });
        shoot_media("files-opening", &Media::default(), &|m| {
            m.page = Page::Files;
            status(true, None)
        });
        let mut song = sample_media();
        song.started(playing(9, false), Instant::now());
        song.clocked(MediaClock {
            session: 9,
            position_us: 61_000_000,
            at: ClientTime(61_000_000_000),
            ..MediaClock::default()
        });
        song.set_art(sample_art());
        shoot_media("playing-song", &song, &|m| {
            m.page = Page::Playing;
            m.hover = Some(Target::Transport(Transport::Visualizer));
            status(true, None)
        });
        let mut film = sample_media();
        film.started(playing(10, true), Instant::now());
        film.clocked(MediaClock {
            session: 10,
            position_us: 4_000_000_000,
            at: ClientTime(61_000_000_000),
            paused: true,
            ..MediaClock::default()
        });
        shoot_media("playing-movie", &film, &|m| {
            m.page = Page::Playing;
            m.hover = Some(Target::Progress);
            Status {
                screen: true,
                ..status(true, None)
            }
        });
        film.tracked(film_tracks(10));
        shoot_media("tracks", &film, &|m| {
            m.page = Page::Tracks;
            m.hover = Some(Target::Track(tracks::Hit::Subtitle(5)));
            status(true, None)
        });
        film.act(
            Intent::Tracks(openloop_protocol::TrackChoice {
                audio: 2,
                ..film.playback().unwrap().choice().unwrap()
            }),
            ClientTime(0),
            Instant::now(),
        );
        shoot_media("tracks-switching-page-2", &film, &|m| {
            m.page = Page::Tracks;
            m.track_pages = [0, 1];
            m.hover = Some(Target::Track(tracks::Hit::Mix));
            status(true, None)
        });
        shoot_media("quality", &film, &|m| {
            m.page = Page::Quality;
            m.hover = Some(Target::Quality(quality::Choice::Resolution(4)));
            status(true, None)
        });
        let (width, height) = crate::screen::CAPTION_PIXELS;
        let mut caption = Canvas::with_font(width, height, 1.0, host_font());
        crate::screen::draw_caption(
            &mut caption,
            "I have been waiting for you for a very long time,\nlonger than you would believe",
        );
        write_png(&dir.join("caption.png"), &caption);
    }

    /// The UHD film's tracks, as the Mac lists them.
    fn film_tracks(session: u32) -> openloop_protocol::MediaTracks {
        use openloop_protocol::{MediaTrack, TrackKind, track_flag};
        let track =
            |id, kind, codec: &str, language: &str, title: &str, layout: &str, flags| MediaTrack {
                id,
                kind,
                codec: codec.into(),
                language: language.into(),
                title: title.into(),
                channels: if layout == "7.1" {
                    8
                } else if layout.is_empty() {
                    0
                } else {
                    6
                },
                layout: layout.into(),
                flags,
            };
        let bitmap = track_flag::BITMAP;
        let mut subtitles = vec![
            track(
                4,
                TrackKind::Subtitle,
                "hdmv_pgs_subtitle",
                "eng",
                "English",
                "",
                bitmap,
            ),
            track(
                5,
                TrackKind::Subtitle,
                "hdmv_pgs_subtitle",
                "eng",
                "English (SDH)",
                "",
                bitmap | track_flag::HEARING_IMPAIRED,
            ),
        ];
        for (id, language, title) in [
            (6, "ara", "Arabic"),
            (7, "bul", "Bulgarian"),
            (8, "chi", "Chinese (Cantonese)"),
            (17, "fre", "French (Canadian)"),
            (19, "ger", "German"),
            (44, "eng", "English (Commentary)"),
        ] {
            let flags = if id == 44 {
                bitmap | track_flag::COMMENTARY
            } else {
                bitmap
            };
            subtitles.push(track(
                id,
                TrackKind::Subtitle,
                "hdmv_pgs_subtitle",
                language,
                title,
                "",
                flags,
            ));
        }
        subtitles.push(track(
            1000,
            TrackKind::Subtitle,
            "subrip",
            "spa",
            "Film.es.srt",
            "",
            track_flag::EXTERNAL,
        ));
        openloop_protocol::MediaTracks {
            session,
            audio: vec![
                track(
                    1,
                    TrackKind::Audio,
                    "truehd",
                    "eng",
                    "English TrueHD Atmos 7.1 @ 3267 Kbps - Original",
                    "7.1",
                    track_flag::ORIGINAL,
                ),
                track(
                    2,
                    TrackKind::Audio,
                    "ac3",
                    "eng",
                    "English AC3 5.1 @ 640 Kbps",
                    "5.1(side)",
                    0,
                ),
                track(
                    3,
                    TrackKind::Audio,
                    "eac3",
                    "eng",
                    "English DDP 5.1 @ 1024 Kbps",
                    "5.1(side)",
                    0,
                ),
            ],
            subtitles,
            chosen: openloop_protocol::TrackChoice {
                audio: 1,
                subtitle: 4,
                forced_only: true,
                ..Default::default()
            },
            note: String::new(),
        }
    }

    /// A gradient picture with a disc, `width` × `height`, in colours from `hue`.
    fn sample_picture(width: usize, height: usize, hue: [f32; 3]) -> Arc<Picture> {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
                let d = (u - 0.65).hypot((v - 0.4) * height as f32 / width as f32);
                let disc = if d < 0.18 {
                    1.0
                } else {
                    0.35 + 0.5 * (1.0 - v)
                };
                rgba.extend(hue.map(|h| ((h * disc + 0.15 * u) * 255.0).min(255.0) as u8));
                rgba.push(255);
            }
        }
        Arc::new(Picture {
            width,
            height,
            rgba,
        })
    }

    fn sample_art() -> Arc<Picture> {
        sample_picture(256, 256, [0.95, 0.45, 0.2])
    }

    fn sample_media() -> Media {
        let names = [
            ("Holiday 2024", MediaKind::Folder),
            ("Extreme Pro", MediaKind::Drive),
            ("beach.jpg", MediaKind::Image),
            (
                "sunset over the harbour with a long name.jpg",
                MediaKind::Image,
            ),
            ("portrait.png", MediaKind::Image),
            ("The Long Film (2019).mkv", MediaKind::Video),
            ("clip.mp4", MediaKind::Video),
            ("01 - Opening.flac", MediaKind::Audio),
            ("02 - Song.mp3", MediaKind::Audio),
            ("waiting.heic", MediaKind::Image),
            ("next-page.jpg", MediaKind::Image),
        ];
        let mut media = folder(names.iter().map(|(n, k)| entry(n, *k)).collect());
        let pictures = [
            ("beach.jpg", sample_picture(256, 170, [0.2, 0.6, 0.95])),
            (
                "sunset over the harbour with a long name.jpg",
                sample_picture(256, 144, [0.95, 0.5, 0.3]),
            ),
            ("portrait.png", sample_picture(170, 256, [0.5, 0.85, 0.4])),
            (
                "The Long Film (2019).mkv",
                sample_picture(256, 107, [0.7, 0.3, 0.9]),
            ),
            ("01 - Opening.flac", sample_art()),
            ("next-page.jpg", sample_picture(256, 192, [0.9, 0.8, 0.2])),
        ];
        for (name, picture) in pictures {
            media.set_thumb(&format!("/home/me/{name}"), Some(picture));
        }
        media.set_thumb("/home/me/clip.mp4", None);
        media
    }
}
