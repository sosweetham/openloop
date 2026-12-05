//! The cinema hall the theatre environment draws around the screen (docs/ARCHITECTURE.md
//! § Media): its walls, its stepped rows of seats and its floor, laid out from the screen and the
//! wearer's eyes, and how far the screen rises to stay clear of the seats from where the eyes are
//! now; and the meshes the theatre draws of it. The hall's frame is the screen's: the wearer's
//! eyes at x = z = 0, the screen ahead down -z, the tracking space's floor at y = 0. Free of
//! Android, so its tests run on the host.

use std::f32::consts::{FRAC_PI_4, TAU};

use glam::{Mat4, Quat, Vec3, Vec4};
use openloop_protocol::Pose;

use crate::screen::Layout;

/// From one row of seats to the next.
pub const PITCH_M: f32 = 1.1;
/// The top of a seat's back above its row's floor.
pub const SEAT_TOP_M: f32 = 0.95;
/// A row's seat backs stand this far behind the eyes of those sitting in it.
pub const SEAT_BACK_M: f32 = 0.32;
/// From one seat to the next along a row.
pub const SEAT_W_M: f32 = 0.56;
/// Half a seat back's width.
const BACK_HALF_W_M: f32 = 0.245;
/// The top of a seat's back, which leans away from the one sitting, runs from this far behind
/// the backs' plane to this far.
const BACK_TOP_Z_M: [f32; 2] = [0.02, 0.13];
/// From the side walls to the seats: the aisles.
pub const AISLE_M: f32 = 1.2;
/// The rows behind the wearer.
pub const ROWS_BEHIND: u32 = 3;
const RISE_BEHIND_M: f32 = 0.32;
/// The least and most a row ahead stands below the one behind it.
const RISE_M: (f32, f32) = (0.22, 0.6);
/// From the eyes the screen was placed for, every seat's top stays at least this far below the
/// lines to the bottom of the picture, across its whole width.
const CLEAR_M: f32 = 0.12;
/// From the eyes as they are, the lines to the bottom of the picture pass at least this far over
/// every seat, or the screen rises.
const MARGIN_M: f32 = 0.05;
/// The lines of sight run to this many stretches of the picture's bottom edge, ends included.
const EDGE_STEPS: u32 = 32;
/// Eyes lower than this are not above a floor the runtime knows (a LOCAL space); the hall's
/// floor goes this far below them instead.
const SEATED_EYES_M: f32 = 1.2;
/// A risen screen's top stays this far under the ceiling.
const CEILING_GAP_M: f32 = 0.4;
/// A risen screen's middle stays within this angle above the eyes it was placed for: higher, the
/// neck tires.
const MOST_LOOK_UP_RAD: f32 = 0.17;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hall {
    /// From the middle to either side wall.
    pub half_width_m: f32,
    pub ceiling_y: f32,
    /// The back wall, behind the wearer.
    pub back_z: f32,
    /// The wall behind the screen.
    pub front_z: f32,
    /// The floor of the wearer's row.
    pub floor_y: f32,
    /// How much lower each row ahead is than the one behind it.
    pub rise_m: f32,
    pub rise_behind_m: f32,
    /// Rows of seats ahead of the wearer's.
    pub rows_ahead: u32,
    /// The open floor between the front row and the screen.
    pub pit_y: f32,
    /// The seats stop this far from the middle.
    pub seats_half_width_m: f32,
}

impl Hall {
    /// The hall for `screen` as it was placed, for eyes at its anchor.
    pub fn new(screen: &Layout) -> Self {
        let screen = screen.placed();
        let eyes = screen.anchor.position[1];
        let floor_y = if eyes > 0.9 {
            0.0
        } else {
            eyes - SEATED_EYES_M
        };
        let (width, height) = screen.size_m;
        let distance = screen.distance_m;
        let top = screen.middle_y + height / 2.0;
        let half_width_m = (width / 2.0 + 1.8).max(3.4);
        let seats_half_width_m = half_width_m - AISLE_M;
        let reach = reach(seats_half_width_m);
        let eye = Vec3::new(0.0, eyes, 0.0);
        let front_clear = (0.3 * width + 0.6).max(1.3);
        let mut rows_ahead = ((distance - front_clear) / PITCH_M).floor().max(0.0) as u32;
        let rise_m = loop {
            let needed = (1..=rows_ahead)
                .map(|row| {
                    let sight = BACK_TOP_Z_M
                        .map(|dz| {
                            let z = -row_z(row) + SEAT_BACK_M + dz;
                            lowest_sight(&screen, eye, z, reach, 0.0)
                        })
                        .into_iter()
                        .fold(f32::INFINITY, f32::min);
                    (floor_y + SEAT_TOP_M + CLEAR_M - sight) / row as f32
                })
                .fold(RISE_M.0, f32::max);
            if needed <= RISE_M.1 || rows_ahead == 0 {
                break needed.min(RISE_M.1);
            }
            rows_ahead -= 1;
        };
        let last_row_y = floor_y - rows_ahead as f32 * rise_m;
        let back_z = ROWS_BEHIND as f32 * PITCH_M + 0.9;
        let high_floor = floor_y + ROWS_BEHIND as f32 * RISE_BEHIND_M;
        Self {
            half_width_m,
            ceiling_y: (top + 1.4).max(high_floor + 2.8).max(eyes + 1.6),
            back_z,
            front_z: -(distance + 0.45 + 0.03 * width),
            floor_y,
            rise_m,
            rise_behind_m: RISE_BEHIND_M,
            rows_ahead,
            pit_y: last_row_y.min(screen.middle_y - height / 2.0 - 0.3),
            seats_half_width_m,
        }
    }

    /// The floor of row `row`: 0 the wearer's, negative ahead, positive behind; past the front
    /// row, the pit. `theatre.frag`'s `level`.
    pub fn level(&self, row: i32) -> f32 {
        if row > 0 {
            self.floor_y + row.min(ROWS_BEHIND as i32) as f32 * self.rise_behind_m
        } else if row.unsigned_abs() <= self.rows_ahead {
            self.floor_y + row as f32 * self.rise_m
        } else {
            self.pit_y
        }
    }

    /// The top edges of every row's seat backs, front and rear: their height, their z, and the
    /// gap in them about the middle, where the wearer's own seat is left out.
    fn back_tops(self) -> impl Iterator<Item = (f32, f32, f32)> {
        let first = -(self.rows_ahead as i32);
        (first..=ROWS_BEHIND as i32).flat_map(move |row| {
            let gap = if row == 0 {
                SEAT_W_M - BACK_HALF_W_M
            } else {
                0.0
            };
            BACK_TOP_Z_M.map(move |dz| {
                let z = row as f32 * PITCH_M + SEAT_BACK_M + dz;
                (self.level(row) + SEAT_TOP_M, z, gap)
            })
        })
    }
}

/// How far `screen` must rise above where it was placed for every line from each of `eyes`,
/// points in the tracking space, to the bottom of its picture to pass [`MARGIN_M`] over the
/// seats: 0 when they all do already, and at most [`most_lift`].
pub fn lift(screen: &Layout, eyes: &[Vec3]) -> f32 {
    let placed = screen.placed();
    let hall = Hall::new(&placed);
    let bottom = placed.middle_y - placed.size_m.1 / 2.0;
    let reach = reach(hall.seats_half_width_m);
    let mut needed = 0.0f32;
    for &eye in eyes {
        let eye = to_hall(&placed, eye);
        for (top, z, gap) in hall.back_tops() {
            for s in crossings(&placed, eye, z, reach, gap) {
                needed = needed.max(eye.y + (top + MARGIN_M - eye.y) / s - bottom);
            }
        }
    }
    needed.min(most_lift(&placed))
}

/// Between the eyes, from the pivot the head nods and tilts about at the top of the neck, in the
/// head's frame.
const NECK_TO_EYES_M: Vec3 = Vec3::new(0.0, 0.08, -0.09);

/// Where `eyes`, in the tracking space, would be with the head level, `orientation` being the
/// head's: the head turned about the neck only. A nod or a glance down carries the eyes down and
/// forward with it but leaves the wearer sitting as they were, so [`lift`] asks from these.
pub fn level_eyes(eyes: &[Vec3; 2], orientation: Quat) -> [Vec3; 2] {
    let forward = orientation * Vec3::NEG_Z;
    if forward.x.hypot(forward.z) < 1e-3 {
        return *eyes;
    }
    let turn = Quat::from_rotation_y(f32::atan2(-forward.x, -forward.z));
    let neck = (eyes[0] + eyes[1]) / 2.0 - orientation * NECK_TO_EYES_M;
    let half = Vec3::X * eyes[0].distance(eyes[1]) / 2.0;
    [-half, half].map(|across| neck + turn * (NECK_TO_EYES_M + across))
}

/// The most `screen` rises: its top stays under the ceiling, and its middle within a comfortable
/// look up from the eyes it was placed for.
pub fn most_lift(screen: &Layout) -> f32 {
    let placed = screen.placed();
    let hall = Hall::new(&placed);
    let top = placed.middle_y + placed.size_m.1 / 2.0;
    let under_ceiling = hall.ceiling_y - CEILING_GAP_M - top;
    let look_up =
        placed.anchor.position[1] - placed.middle_y + placed.distance_m * MOST_LOOK_UP_RAD.tan();
    under_ceiling.min(look_up).max(0.0)
}

/// How far from the middle a row's seat backs reach.
fn reach(seats_half_width_m: f32) -> f32 {
    (seats_half_width_m / SEAT_W_M).floor() * SEAT_W_M + BACK_HALF_W_M
}

/// The bottom edge of `screen`'s picture in the hall's frame, side to side, as x and z: along
/// its cylinder, which comes nearer the eyes towards its ends, when it is curved.
fn lower_edge(screen: &Layout) -> impl Iterator<Item = (f32, f32)> + use<> {
    let (width, _) = screen.size_m;
    let (distance, radius) = (screen.distance_m, screen.radius_m);
    (0..=EDGE_STEPS).map(move |i| {
        let across = i as f32 / EDGE_STEPS as f32 - 0.5;
        match radius {
            Some(r) => {
                let angle = across * width / r;
                (r * angle.sin(), -distance + r * (1.0 - angle.cos()))
            }
            None => (across * width, -distance),
        }
    })
}

/// Where the lines from `eye`, in the hall's frame, to the bottom of `screen`'s picture cross
/// the upright plane at `z` over seats, as the share of the way along: those that cross it within
/// `reach` of the middle and outside `gap` of it.
fn crossings(
    screen: &Layout,
    eye: Vec3,
    z: f32,
    reach: f32,
    gap: f32,
) -> impl Iterator<Item = f32> + use<> {
    lower_edge(screen).filter_map(move |(x, edge_z)| {
        let s = (z - eye.z) / (edge_z - eye.z);
        let across = (eye.x + (x - eye.x) * s).abs();
        (s.is_finite() && s > 0.0 && s < 1.0 && across <= reach && across >= gap).then_some(s)
    })
}

/// The lowest any line from `eye` to the bottom of `screen`'s picture passes over the seats at
/// the plane `z`; infinite when none crosses it there.
fn lowest_sight(screen: &Layout, eye: Vec3, z: f32, reach: f32, gap: f32) -> f32 {
    let bottom = screen.middle_y - screen.size_m.1 / 2.0;
    crossings(screen, eye, z, reach, gap)
        .map(|s| eye.y + (bottom - eye.y) * s)
        .fold(f32::INFINITY, f32::min)
}

/// The tracking space's `point` in the hall of `screen`: [`Mesh::to_tracking`] the other way.
pub fn to_hall(screen: &Layout, point: Vec3) -> Vec3 {
    let [x, _, z] = screen.anchor.position;
    let forward = screen.forward();
    let (dx, dz) = (point.x - x, point.z - z);
    Vec3::new(
        dx * -forward.z + dz * forward.x,
        point.y,
        -(dx * forward.x + dz * forward.z),
    )
}

/// Whether the screen's layer goes under the hall's. The compositor reprojects a projection layer
/// late for a missed frame for the head's turn only, but puts a quad or cylinder where it belongs
/// for the head's every move, so the hall's hole slides against the picture while frames are
/// missed. The hall then goes under the screen, its front wall behind it, until frames have come
/// on time for [`Self::ON_TIME_S`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underlay {
    on_time_s: f32,
}

impl Default for Underlay {
    fn default() -> Self {
        Self {
            on_time_s: Self::ON_TIME_S,
        }
    }
}

impl Underlay {
    pub const ON_TIME_S: f32 = 3.0;

    /// Whether the screen goes under the hall this frame, `dt` seconds after the last, which
    /// `missed` a display frame or not.
    pub fn frame(&mut self, missed: bool, dt: f32) -> bool {
        self.on_time_s = if missed {
            0.0
        } else {
            (self.on_time_s + dt).min(Self::ON_TIME_S)
        };
        self.under()
    }

    pub fn under(&self) -> bool {
        self.on_time_s >= Self::ON_TIME_S
    }
}

/// Whether a frame displayed at `display_ns` missed one, the last having been displayed at
/// `last_ns`, `period_ns` apart.
pub fn missed_frame(display_ns: i64, last_ns: Option<i64>, period_ns: i64) -> bool {
    last_ns.is_some_and(|last| display_ns - last > period_ns + period_ns / 2)
}

/// The screen's lift as the wearer settles: it follows the lift [`lift`] asks for only once the
/// ask has held for a while, so that a nod or a glance down never moves the screen, eases there,
/// and comes down again only once the ask has fallen well below for longer still.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lift {
    now_m: f32,
    from_m: f32,
    target_m: f32,
    /// Since the target last changed.
    easing_s: f32,
    pending: Option<Pending>,
}

/// An ask to move the screen that has not held long enough yet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    up: bool,
    /// The least of the ask while it rises, the most while it falls: what held all along.
    held_m: f32,
    for_s: f32,
}

impl Lift {
    /// Over this long, eased in and out, the screen moves to a new lift.
    pub const EASE_S: f32 = 0.8;
    /// An ask above the target must hold this long to raise the screen.
    pub const RISE_AFTER_S: f32 = 0.6;
    /// An ask well below the target must hold this long to lower it.
    pub const FALL_AFTER_S: f32 = 3.0;
    /// The screen goes this much higher than asked, so that the next small slump leaves it.
    pub const HEADROOM_M: f32 = 0.04;
    /// The ask must fall this far below the target, past the headroom, to lower the screen, or
    /// half the target when that is less.
    pub const FALL_SLACK_M: f32 = 0.1;

    pub fn now(&self) -> f32 {
        self.now_m
    }

    /// Straight to `asked`, at most `most`: the screen has just been placed, sized or curved,
    /// and moves anyway.
    pub fn snap(&mut self, asked: f32, most: f32) {
        let target = Self::target_for(asked, most);
        *self = Self {
            now_m: target,
            from_m: target,
            target_m: target,
            easing_s: Self::EASE_S,
            pending: None,
        };
    }

    /// Follows `asked`, at most `most`, `dt` seconds on; while `hold`, as while the wearer works
    /// the menu, the screen only finishes a move it began.
    pub fn follow(&mut self, asked: f32, most: f32, dt: f32, hold: bool) {
        let up = asked > self.target_m && self.target_m < most;
        // Relative to a low target, so that a screen lifted a little still comes all the way
        // down when the ask goes.
        let slack = Self::FALL_SLACK_M.min(self.target_m / 2.0);
        let down = Self::target_for(asked, most) < self.target_m - slack;
        self.pending = match self.pending {
            _ if hold || !(up || down) => None,
            Some(p) if p.up == up => Some(Pending {
                up,
                held_m: if up {
                    p.held_m.min(asked)
                } else {
                    p.held_m.max(asked)
                },
                for_s: p.for_s + dt,
            }),
            _ => Some(Pending {
                up,
                held_m: asked,
                for_s: 0.0,
            }),
        };
        if let Some(p) = self.pending {
            let after = if p.up {
                Self::RISE_AFTER_S
            } else {
                Self::FALL_AFTER_S
            };
            if p.for_s >= after {
                self.head_for(Self::target_for(p.held_m, most));
            }
        }
        self.ease(dt);
    }

    /// Eases to `asked`, at most `most`, `dt` seconds on, without waiting for the ask to hold:
    /// the seats have gone.
    pub fn ease_to(&mut self, asked: f32, most: f32, dt: f32) {
        let target = Self::target_for(asked, most);
        if target != self.target_m {
            self.head_for(target);
        }
        self.ease(dt);
    }

    fn head_for(&mut self, target_m: f32) {
        self.from_m = self.now_m;
        self.target_m = target_m;
        self.easing_s = 0.0;
        self.pending = None;
    }

    fn ease(&mut self, dt: f32) {
        self.easing_s = (self.easing_s + dt).min(Self::EASE_S);
        let k = self.easing_s / Self::EASE_S;
        self.now_m = self.from_m + (self.target_m - self.from_m) * k * k * (3.0 - 2.0 * k);
    }

    fn target_for(asked: f32, most: f32) -> f32 {
        if asked > 0.0 {
            (asked + Self::HEADROOM_M).min(most)
        } else {
            0.0
        }
    }
}

/// What `theatre.frag` is told of the screen and its hall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniforms {
    /// `u_screen`: width, height, the middle's height, distance.
    pub screen: [f32; 4],
    /// `u_room`: the side walls' x, the ceiling's y, the back wall's z, the front wall's z.
    pub room: [f32; 4],
    /// `u_floor`: the wearer's row's floor, each row's rise ahead and behind, the pit's floor.
    pub floor: [f32; 4],
    /// `u_seats`: the rows ahead, and how far from the middle the seats go.
    pub seats: [f32; 2],
}

impl Uniforms {
    /// The hall laid out for `screen` as it was placed, around the screen where it stands now.
    pub fn new(screen: &Layout) -> Self {
        let hall = Hall::new(screen);
        let (width, height) = screen.size_m;
        Self {
            screen: [width, height, screen.middle_y, screen.distance_m],
            room: [hall.half_width_m, hall.ceiling_y, hall.back_z, hall.front_z],
            floor: [hall.floor_y, hall.rise_m, hall.rise_behind_m, hall.pit_y],
            seats: [hall.rows_ahead as f32, hall.seats_half_width_m],
        }
    }
}

/// How far ahead of the wearer row `row` sits.
pub fn row_z(row: u32) -> f32 {
    row as f32 * PITCH_M
}

/// What a triangle of the hall is, for `theatre.frag` to shade it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Seat,
    /// A row's floor, the pit's, or the floor behind the last row.
    Floor,
    /// The face of a step between two rows' floors.
    Riser,
    /// The side walls.
    Wall,
    /// The folded drapes along the side walls by the screen.
    Drape,
    Ceiling,
    BackWall,
    /// The velvet wall behind the screen.
    FrontWall,
    /// Where the screen's layer shows through: the hall is clear there.
    Screen,
}

impl Material {
    const ALL: [Self; 9] = [
        Self::Seat,
        Self::Floor,
        Self::Riser,
        Self::Wall,
        Self::Drape,
        Self::Ceiling,
        Self::BackWall,
        Self::FrontWall,
        Self::Screen,
    ];

    fn glsl_name(self) -> &'static str {
        match self {
            Self::Seat => "SEAT",
            Self::Floor => "FLOOR",
            Self::Riser => "RISER",
            Self::Wall => "WALL",
            Self::Drape => "DRAPE",
            Self::Ceiling => "CEILING",
            Self::BackWall => "BACK_WALL",
            Self::FrontWall => "FRONT_WALL",
            Self::Screen => "SCREEN",
        }
    }
}

/// The layout's numbers and the materials as `theatre.frag` names them, for `theatre.rs` to put
/// in front of it.
pub fn shader_constants() -> String {
    let mut out = format!(
        "const float PITCH = {PITCH_M:?};\nconst float ROWS_BEHIND = {:?};\nconst float SEAT_W = \
         {SEAT_W_M:?};\nconst float SEAT_BACK = {SEAT_BACK_M:?};\n",
        ROWS_BEHIND as f32
    );
    for material in Material::ALL {
        out += &format!(
            "const int {} = {};\n",
            material.glsl_name(),
            material as i32
        );
    }
    out
}

/// One corner of the hall's triangles, in the hall's frame, as `theatre.vert` reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Of unit length.
    pub normal: [f32; 3],
    /// The [`Material`], the row whose floor it stands on (for a riser, the row above it), and
    /// how much of the light it takes.
    pub info: [f32; 3],
}

/// A seat's parts, from the middle of its place on its row's floor: x across, y up, z from the
/// backs' plane, the seat facing -z. `theatre.frag` takes the 0.45..1 of the light by height.
struct Part {
    middle: Vec3,
    half: Vec3,
    round: f32,
    shade: f32,
    /// Leans away from the one sitting, sheared back with height.
    leans: bool,
    /// Steps of each rounded edge's quarter turn.
    steps: u32,
}

/// The back's middle stands this high; its frame shears back [`LEAN`] per metre from
/// [`LEAN_FROM_M`] up.
const BACK: Part = Part {
    middle: Vec3::new(0.0, 0.68, 0.0),
    half: Vec3::new(BACK_HALF_W_M, SEAT_TOP_M - 0.68, 0.055),
    round: 0.05,
    shade: 1.0,
    leans: true,
    steps: 2,
};
const CUSHION: Part = Part {
    middle: Vec3::new(0.0, 0.42, -0.27),
    half: Vec3::new(0.24, 0.07, 0.22),
    round: 0.05,
    shade: 1.0,
    leans: false,
    steps: 2,
};
const BASE: Part = Part {
    middle: Vec3::new(0.0, 0.18, -0.2),
    half: Vec3::new(0.2, 0.17, 0.13),
    round: 0.02,
    shade: 0.6,
    leans: false,
    steps: 1,
};
/// Between two seats, shared by both; its x is the seats' boundary.
const ARM: Part = Part {
    middle: Vec3::new(0.0, 0.33, -0.2),
    half: Vec3::new(0.032, 0.31, 0.25),
    round: 0.025,
    shade: 0.85,
    leans: false,
    steps: 2,
};
const LEAN: f32 = 0.14;
const LEAN_FROM_M: f32 = 0.42;

/// The drapes hang from the front wall this far along the side walls.
const DRAPE_M: f32 = 3.0;
/// From one fold of a drape to the next, and how deep its folds go off the wall.
const FOLD_M: f32 = 0.42;
const FOLD_DEPTH_M: (f32, f32) = (0.03, 0.11);
const FOLD_STEPS: u32 = 12;
/// A curved screen's edge is cut into chords at most this angle apart.
const SCREEN_STEP_RAD: f32 = 0.02;

/// What the mesh of a screen's hall depends on: a screen that only rises keeps its hall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshKey {
    hall: Hall,
    size_m: (f32, f32),
    distance_m: f32,
    middle_y: f32,
    radius_m: Option<f32>,
}

impl MeshKey {
    pub fn new(screen: &Layout) -> Self {
        let placed = screen.placed();
        Self {
            hall: Hall::new(&placed),
            size_m: placed.size_m,
            distance_m: placed.distance_m,
            middle_y: placed.middle_y,
            radius_m: placed.radius_m,
        }
    }
}

/// The hall's triangles in its own frame: seats, floor and walls, then the screen's, which
/// stand where it was placed and rise with it.
#[derive(Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// `indices[..hall_indices]` are the hall's; the rest are the screen's.
    pub hall_indices: usize,
}

impl Mesh {
    /// The hall laid out for `screen` as it was placed.
    pub fn new(screen: &Layout) -> Self {
        let placed = screen.placed();
        let hall = Hall::new(&placed);
        let mut mesh = Self::default();
        // Nearest first, as near as a fixed order can be, so that what stands behind is hidden
        // before it is shaded.
        mesh.seats(&hall);
        mesh.floor(&hall);
        mesh.drapes(&hall);
        mesh.room(&hall);
        mesh.hall_indices = mesh.indices.len();
        mesh.screen(&placed);
        mesh
    }

    /// `x` across `-last..=last` seats from the middle.
    pub fn seats_in_a_row(hall: &Hall) -> i32 {
        (hall.seats_half_width_m / SEAT_W_M).floor() as i32
    }

    fn seats(&mut self, hall: &Hall) {
        let last = Self::seats_in_a_row(hall);
        // The wearer's row, then outwards ahead and behind, so the nearest seats hide the rest.
        let ahead = (1..=hall.rows_ahead as i32).map(|r| -r);
        for row in std::iter::once(0)
            .chain(ahead)
            .chain(1..=ROWS_BEHIND as i32)
        {
            let place = Vec3::new(0.0, hall.level(row), row as f32 * PITCH_M + SEAT_BACK_M);
            for seat in -last..=last {
                let at = place + Vec3::X * seat as f32 * SEAT_W_M;
                // The wearer's own seat is where they are; only its arms stand.
                if row != 0 || seat != 0 {
                    for part in [&BACK, &CUSHION, &BASE] {
                        self.part(part, at, row);
                    }
                }
            }
            for arm in -last - 1..=last {
                let at = place + Vec3::X * (arm as f32 + 0.5) * SEAT_W_M;
                self.part(&ARM, at, row);
            }
        }
    }

    /// `part` of the seat whose place is `at` on row `row`'s floor: a box rounded by
    /// `part.round`, the sum of its inner box and a sphere, whose faces are each a grid. Along
    /// each of a face's two axes the grid runs around the rounding from 45 degrees to the face,
    /// across it, and on to 45 degrees past it, where the next face takes over.
    fn part(&mut self, part: &Part, at: Vec3, row: i32) {
        let inner = part.half - Vec3::splat(part.round);
        let steps = part.steps;
        let edge: Vec<(f32, f32)> = (0..=steps)
            .map(|k| (-1.0, -(FRAC_PI_4 * (steps - k) as f32 / steps as f32).tan()))
            .chain((0..=steps).map(|k| (1.0, (FRAC_PI_4 * k as f32 / steps as f32).tan())))
            .collect();
        let n = edge.len();
        let info = [Material::Seat as i32 as f32, row as f32, part.shade];
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let first = self.vertices.len() as u32;
                for &(side_v, along_v) in &edge {
                    for &(side_u, along_u) in &edge {
                        let mut towards = Vec3::ZERO;
                        towards[axis] = side;
                        towards[u] = along_u;
                        towards[v] = along_v;
                        let normal = towards.normalize();
                        let mut corner = Vec3::ZERO;
                        corner[axis] = side * inner[axis];
                        corner[u] = side_u * inner[u];
                        corner[v] = side_v * inner[v];
                        let mut p = part.middle + corner + normal * part.round;
                        let mut normal = normal;
                        if part.leans {
                            p.z += (p.y - LEAN_FROM_M) * LEAN;
                            normal = Vec3::new(normal.x, normal.y - LEAN * normal.z, normal.z)
                                .normalize();
                        }
                        self.vertices.push(Vertex {
                            position: (at + p).to_array(),
                            normal: normal.to_array(),
                            info,
                        });
                    }
                }
                for j in 0..n - 1 {
                    for i in 0..n - 1 {
                        let k = |i: usize, j: usize| first + (j * n + i) as u32;
                        self.quad([k(i, j), k(i + 1, j), k(i + 1, j + 1), k(i, j + 1)]);
                    }
                }
            }
        }
    }

    fn floor(&mut self, hall: &Hall) {
        let pit = -(hall.rows_ahead as i32) - 1;
        let behind = ROWS_BEHIND as i32;
        let x = hall.half_width_m;
        for row in pit..=behind {
            let y = hall.level(row);
            let front = if row == pit {
                hall.front_z
            } else {
                (row as f32 - 0.5) * PITCH_M
            };
            let back = if row == behind {
                hall.back_z
            } else {
                (row as f32 + 0.5) * PITCH_M
            };
            self.rectangle(
                [
                    Vec3::new(-x, y, front),
                    Vec3::new(x, y, front),
                    Vec3::new(x, y, back),
                    Vec3::new(-x, y, back),
                ],
                Vec3::Y,
                [Material::Floor as i32 as f32, row as f32, 1.0],
            );
            let above = hall.level(row + 1);
            if row < behind && above > y + 1e-4 {
                self.rectangle(
                    [
                        Vec3::new(-x, y, back),
                        Vec3::new(x, y, back),
                        Vec3::new(x, above, back),
                        Vec3::new(-x, above, back),
                    ],
                    Vec3::NEG_Z,
                    [Material::Riser as i32 as f32, (row + 1) as f32, 1.0],
                );
            }
        }
    }

    /// The walls and the ceiling, each from the lowest floor, which hides what is below it.
    fn room(&mut self, hall: &Hall) {
        let (x, top, low) = (hall.half_width_m, hall.ceiling_y, hall.pit_y);
        let (front, back) = (hall.front_z, hall.back_z);
        let info = |material: Material| [material as i32 as f32, 0.0, 1.0];
        for side in [-1.0, 1.0] {
            self.rectangle(
                [
                    Vec3::new(side * x, low, front),
                    Vec3::new(side * x, low, back),
                    Vec3::new(side * x, top, back),
                    Vec3::new(side * x, top, front),
                ],
                Vec3::X * -side,
                info(Material::Wall),
            );
        }
        self.rectangle(
            [
                Vec3::new(-x, top, front),
                Vec3::new(x, top, front),
                Vec3::new(x, top, back),
                Vec3::new(-x, top, back),
            ],
            Vec3::NEG_Y,
            info(Material::Ceiling),
        );
        let back_floor = hall.level(ROWS_BEHIND as i32);
        self.rectangle(
            [
                Vec3::new(-x, back_floor, back),
                Vec3::new(x, back_floor, back),
                Vec3::new(x, top, back),
                Vec3::new(-x, top, back),
            ],
            Vec3::NEG_Z,
            info(Material::BackWall),
        );
        self.rectangle(
            [
                Vec3::new(-x, low, front),
                Vec3::new(x, low, front),
                Vec3::new(x, top, front),
                Vec3::new(-x, top, front),
            ],
            Vec3::Z,
            info(Material::FrontWall),
        );
    }

    /// A drape down each side wall from the front wall, its folds standing off the wall by
    /// `depth(z)`, and the drape's edge where it ends.
    fn drapes(&mut self, hall: &Hall) {
        let (low, top) = (hall.pit_y, hall.ceiling_y);
        let (mean, swing) = (
            (FOLD_DEPTH_M.0 + FOLD_DEPTH_M.1) / 2.0,
            (FOLD_DEPTH_M.1 - FOLD_DEPTH_M.0) / 2.0,
        );
        let k = TAU / FOLD_M;
        let depth = |s: f32| mean + swing * (s * k).sin();
        let slope = |s: f32| swing * k * (s * k).cos();
        let steps = (DRAPE_M / FOLD_M * FOLD_STEPS as f32).ceil() as u32;
        let info = [Material::Drape as i32 as f32, 0.0, 1.0];
        for side in [-1.0f32, 1.0] {
            let wall = side * hall.half_width_m;
            let first = self.vertices.len() as u32;
            for i in 0..=steps {
                let s = DRAPE_M * i as f32 / steps as f32;
                let x = wall - side * depth(s);
                let normal = Vec3::new(-side, 0.0, -slope(s)).normalize();
                for y in [low, top] {
                    self.vertices.push(Vertex {
                        position: [x, y, hall.front_z + s],
                        normal: normal.to_array(),
                        info,
                    });
                }
            }
            for i in 0..steps {
                let k = |i: u32, high: u32| first + 2 * i + high;
                self.quad([k(i, 0), k(i + 1, 0), k(i + 1, 1), k(i, 1)]);
            }
            let end = hall.front_z + DRAPE_M;
            let x = wall - side * depth(DRAPE_M);
            self.rectangle(
                [
                    Vec3::new(wall, low, end),
                    Vec3::new(x, low, end),
                    Vec3::new(x, top, end),
                    Vec3::new(wall, top, end),
                ],
                Vec3::Z,
                info,
            );
        }
    }

    /// The screen as it was placed: its quad, or its cylinder cut into chords.
    fn screen(&mut self, screen: &Layout) {
        let (width, height) = screen.size_m;
        let (low, high) = (
            screen.middle_y - height / 2.0,
            screen.middle_y + height / 2.0,
        );
        let info = [Material::Screen as i32 as f32, 0.0, 1.0];
        let first = self.vertices.len() as u32;
        let columns = match screen.radius_m {
            Some(radius) => {
                let angle = width / radius;
                let steps = (angle / SCREEN_STEP_RAD).ceil().max(1.0) as u32;
                (0..=steps)
                    .map(|i| {
                        let a = angle * (i as f32 / steps as f32 - 0.5);
                        let (sin, cos) = a.sin_cos();
                        let at =
                            Vec3::new(radius * sin, 0.0, -screen.distance_m + radius * (1.0 - cos));
                        (at, Vec3::new(-sin, 0.0, cos))
                    })
                    .collect::<Vec<_>>()
            }
            None => [-0.5, 0.5]
                .map(|s| (Vec3::new(s * width, 0.0, -screen.distance_m), Vec3::Z))
                .to_vec(),
        };
        for &(at, normal) in &columns {
            for y in [low, high] {
                self.vertices.push(Vertex {
                    position: [at.x, y, at.z],
                    normal: normal.to_array(),
                    info,
                });
            }
        }
        for i in 0..columns.len() as u32 - 1 {
            let k = |i: u32, high: u32| first + 2 * i + high;
            self.quad([k(i, 0), k(i + 1, 0), k(i + 1, 1), k(i, 1)]);
        }
    }

    /// A rectangle, `corners` in order around it, facing `normal`.
    fn rectangle(&mut self, corners: [Vec3; 4], normal: Vec3, info: [f32; 3]) {
        let first = self.vertices.len() as u32;
        for corner in corners {
            self.vertices.push(Vertex {
                position: corner.to_array(),
                normal: normal.to_array(),
                info,
            });
        }
        self.quad([first, first + 1, first + 2, first + 3]);
    }

    /// Two triangles over the quad `k`, in order around it, each wound counter-clockwise as seen
    /// from the side its vertices' normals face, so that the back faces can be culled.
    fn quad(&mut self, k: [u32; 4]) {
        for [a, b, c] in [[k[0], k[1], k[2]], [k[0], k[2], k[3]]] {
            let at = |i: u32| Vec3::from_array(self.vertices[i as usize].position);
            let facing = |i: u32| Vec3::from_array(self.vertices[i as usize].normal);
            let turn = (at(b) - at(a)).cross(at(c) - at(a));
            if turn.length_squared() < 1e-14 {
                continue;
            }
            if turn.dot(facing(a) + facing(b) + facing(c)) >= 0.0 {
                self.indices.extend([a, b, c]);
            } else {
                self.indices.extend([a, c, b]);
            }
        }
    }

    /// The hall's frame to the tracking space, for `screen` where it was placed, column-major:
    /// the hall's x is the wearer's right, its y up, its z back from the screen, its origin on the
    /// tracking space's floor under the eyes.
    pub fn to_tracking(screen: &Layout) -> [f32; 16] {
        let forward = screen.forward();
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        let [x, _, z] = screen.anchor.position;
        [
            right.x, 0.0, right.z, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            -forward.x, 0.0, -forward.z, 0.0, //
            x, 0.0, z, 1.0,
        ]
    }
}

/// The nearest the hall is drawn to the eye: nearer than the arms of the wearer's own seat.
const NEAR_M: f32 = 0.05;

/// From the hall's frame of `screen` to the clip space of an eye at `pose` whose field of view
/// has the tangents `[left, right, down, up]`, column-major as GL takes it, from [`NEAR_M`] out
/// to no far plane.
pub fn eye_clip(screen: &Layout, pose: &Pose, [left, right, down, up]: [f32; 4]) -> [f32; 16] {
    let (width, height) = (right - left, up - down);
    let projection = Mat4::from_cols(
        Vec4::new(2.0 / width, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / height, 0.0, 0.0),
        Vec4::new((right + left) / width, (up + down) / height, -1.0, -1.0),
        Vec4::new(0.0, 0.0, -2.0 * NEAR_M, 0.0),
    );
    let eye = Mat4::from_rotation_translation(
        Quat::from_array(pose.orientation),
        Vec3::from_array(pose.position),
    );
    let hall = Mat4::from_cols_array(&Mesh::to_tracking(screen));
    (projection * eye.inverse() * hall).to_cols_array()
}

/// What `theatre.frag` is lit by from the screen where it is now, in the hall's frame: each third
/// of the picture as a rectangular light, its middle and the way it faces, and the area of each.
pub fn screen_lights(screen: &Layout) -> ([[f32; 4]; 3], [[f32; 4]; 3]) {
    let (width, height) = screen.size_m;
    let third = width / 3.0;
    let area = third * height;
    let mut at = [[0.0; 4]; 3];
    let mut facing = [[0.0; 4]; 3];
    for i in 0..3 {
        let k = i as f32 - 1.0;
        let (p, n) = match screen.radius_m {
            Some(radius) => {
                let (sin, cos) = (k * third / radius).sin_cos();
                (
                    Vec3::new(
                        radius * sin,
                        screen.middle_y,
                        -screen.distance_m + radius - radius * cos,
                    ),
                    Vec3::new(-sin, 0.0, cos),
                )
            }
            None => (
                Vec3::new(k * third, screen.middle_y, -screen.distance_m),
                Vec3::Z,
            ),
        };
        at[i] = [p.x, p.y, p.z, area];
        facing[i] = [n.x, n.y, n.z, 0.0];
    }
    (at, facing)
}

#[cfg(test)]
mod tests {
    use openloop_protocol::Pose;

    use super::*;
    use crate::screen::{self, CURVES, SIZES, View};

    /// `theatre.frag`'s `level`, by z.
    fn floor_at(hall: &Hall, z: f32) -> f32 {
        hall.level((z / PITCH_M).round() as i32)
    }

    fn screen_at(eyes: f32, size: usize, curve: usize) -> Layout {
        let head = Pose {
            position: [0.4, eyes, -1.0],
            orientation: Quat::from_rotation_y(0.7).to_array(),
        };
        let view = View::default().resized(size as i8 - 1).bent(curve as i8);
        Layout::new(&screen::anchor(&head), view, 16.0 / 9.0, true)
    }

    /// The tracking space's point `offset` from the screen's anchor, in the hall's frame: x right,
    /// y up, z back.
    fn eye_at(screen: &Layout, offset: Vec3) -> Vec3 {
        let forward = screen.forward();
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        Vec3::from_array(screen.anchor.position) + right * offset.x + Vec3::Y * offset.y
            - forward * offset.z
    }

    /// The least any line from `eye`, in the tracking space, to the bottom of `screen`'s
    /// picture passes over a seat back's top, found by walking 400 points of that edge, and every
    /// row's front and rear top edge: positive when every line clears every seat.
    fn least_clearance(screen: &Layout, eye: Vec3) -> f32 {
        let hall = Hall::new(screen);
        let eye = to_hall(screen, eye);
        let (width, height) = screen.size_m;
        let bottom = screen.middle_y - height / 2.0;
        let last = (hall.seats_half_width_m / SEAT_W_M).floor();
        let mut least = f32::INFINITY;
        for i in 0..=400 {
            let across = i as f32 / 400.0 - 0.5;
            let point = match screen.radius_m {
                Some(r) => {
                    let a = across * width / r;
                    Vec3::new(r * a.sin(), bottom, -screen.distance_m + r - r * a.cos())
                }
                None => Vec3::new(across * width, bottom, -screen.distance_m),
            };
            for row in -(hall.rows_ahead as i32)..=ROWS_BEHIND as i32 {
                for dz in BACK_TOP_Z_M {
                    let z = row as f32 * PITCH_M + SEAT_BACK_M + dz;
                    let s = (z - eye.z) / (point.z - eye.z);
                    if !(0.0..1.0).contains(&s) {
                        continue;
                    }
                    let at = eye + (point - eye) * s;
                    let seat = (at.x / SEAT_W_M).round();
                    let own = row == 0 && seat == 0.0;
                    let on_back = seat.abs() <= last
                        && (at.x - seat * SEAT_W_M).abs() <= BACK_HALF_W_M
                        && !own;
                    if on_back {
                        least = least.min(at.y - (hall.level(row) + SEAT_TOP_M));
                    }
                }
            }
        }
        least
    }

    #[test]
    fn the_hall_frame_puts_the_wearer_at_its_origin_and_the_screen_ahead() {
        let screen = screen_at(1.6, 1, 0);
        let eyes = to_hall(&screen, Vec3::from_array(screen.anchor.position));
        assert!(eyes.x.abs() < 1e-5 && eyes.z.abs() < 1e-5 && (eyes.y - 1.6).abs() < 1e-5);
        let middle = to_hall(&screen, screen.middle());
        assert!(middle.x.abs() < 1e-4 && (middle.z + screen.distance_m).abs() < 1e-4);
        let leaning = to_hall(&screen, eye_at(&screen, Vec3::new(0.3, 0.0, -0.2)));
        assert!((leaning.x - 0.3).abs() < 1e-4 && (leaning.z + 0.2).abs() < 1e-4);
    }

    #[test]
    fn from_where_it_was_placed_no_seat_rises_into_any_part_of_the_picture() {
        for eyes in [1.05, 1.2, 1.6, 1.8] {
            for size in 0..SIZES.len() {
                for curve in 0..CURVES.len() {
                    let screen = screen_at(eyes, size, curve);
                    let hall = Hall::new(&screen);
                    let eye = Vec3::from_array(screen.anchor.position);
                    let clear = least_clearance(&screen, eye);
                    assert!(
                        clear >= CLEAR_M - 1e-3,
                        "eyes {eyes} size {size} curve {curve}: {clear} over the seats, {} rows",
                        hall.rows_ahead
                    );
                    assert_eq!(lift(&screen, &[eye]), 0.0, "it stays where it was put");
                    let (width, height) = screen.size_m;
                    assert!(
                        hall.pit_y < screen.middle_y - height / 2.0,
                        "it clears the floor"
                    );
                    assert!(hall.ceiling_y > screen.middle_y + height / 2.0);
                    assert!(hall.half_width_m > width / 2.0 + 1.0);
                    assert!(hall.front_z < -screen.distance_m, "the wall is behind it");
                    assert!(hall.seats_half_width_m > 1.0);
                }
            }
        }
    }

    #[test]
    fn the_large_screens_keep_their_rows_however_curved() {
        for curve in 0..CURVES.len() {
            for size in 3..SIZES.len() {
                let hall = Hall::new(&screen_at(1.2, size, curve));
                assert!(hall.rows_ahead >= 2, "size {size} curve {curve}: {hall:?}");
            }
        }
    }

    #[test]
    fn the_screen_rises_just_enough_for_eyes_that_sink_or_lean() {
        let mut lifted_some = false;
        for size in 0..SIZES.len() {
            for curve in 0..CURVES.len() {
                let screen = screen_at(1.2, size, curve);
                for offset in [
                    Vec3::new(0.0, -0.25, 0.0),
                    Vec3::new(0.0, -0.15, 0.1),
                    Vec3::new(0.4, -0.2, 0.0),
                    Vec3::new(-0.4, -0.1, -0.3),
                    Vec3::new(0.0, -0.3, 0.4),
                ] {
                    let eye = eye_at(&screen, offset);
                    // Each eye, as the headset's two would be.
                    let eyes = [eye - Vec3::X * 0.032, eye + Vec3::X * 0.032];
                    let up = lift(&screen, &eyes);
                    let most = most_lift(&screen);
                    assert!((0.0..=most).contains(&up), "{up} of {most}");
                    if up == 0.0 {
                        for eye in eyes {
                            assert!(least_clearance(&screen, eye) >= MARGIN_M - 1e-3);
                        }
                        continue;
                    }
                    lifted_some = true;
                    let risen = screen.lifted(up);
                    let clear = eyes.map(|eye| least_clearance(&risen, eye));
                    if up < most {
                        let least = clear[0].min(clear[1]);
                        // The lift takes each row as one long back, so a line through the gap
                        // between two backs may pass a little higher than it must.
                        assert!(
                            (MARGIN_M - 2e-3..MARGIN_M + 0.03).contains(&least),
                            "size {size} curve {curve} {offset}: {least} over the seats"
                        );
                        let short = screen.lifted(up - 0.02);
                        let clear = eyes.map(|eye| least_clearance(&short, eye));
                        assert!(clear[0].min(clear[1]) < MARGIN_M, "no higher than it must");
                    }
                }
            }
        }
        assert!(
            lifted_some,
            "eyes that sink a quarter metre see the seats rise"
        );
    }

    #[test]
    fn a_risen_screen_stays_under_the_ceiling_and_within_a_look_up() {
        for size in 0..SIZES.len() {
            for curve in 0..CURVES.len() {
                let screen = screen_at(1.2, size, curve);
                let most = most_lift(&screen);
                let hall = Hall::new(&screen);
                let risen = screen.lifted(most);
                let top = risen.middle_y + risen.size_m.1 / 2.0;
                assert!(top <= hall.ceiling_y - CEILING_GAP_M + 1e-4);
                let look_up = (risen.middle_y - 1.2) / screen.distance_m;
                assert!(look_up.atan() <= MOST_LOOK_UP_RAD + 1e-4);
                assert!(most > 0.2, "size {size}: {most}");
                // An eye on the floor asks for the most, and gets no more.
                let floor = eye_at(&screen, Vec3::new(0.0, -1.1, 0.0));
                assert!(lift(&screen, &[floor]) <= most);
                assert_eq!(
                    Hall::new(&risen),
                    hall,
                    "the hall stays where it was laid out"
                );
            }
        }
    }

    #[test]
    fn the_lift_waits_out_a_nod_and_eases_up_and_slowly_down() {
        let dt = 1.0 / 90.0;
        let most = 1.0;
        let run = |lift: &mut Lift, asked: f32, seconds: f32, hold: bool| {
            for _ in 0..(seconds / dt).round() as u32 {
                lift.follow(asked, most, dt, hold);
            }
        };
        let mut lift = Lift::default();
        run(&mut lift, 0.3, Lift::RISE_AFTER_S * 0.7, false);
        run(&mut lift, 0.0, 0.5, false);
        assert_eq!(lift.now(), 0.0, "a nod moves nothing");

        run(&mut lift, 0.3, Lift::RISE_AFTER_S + 0.05, false);
        let started = lift.now();
        assert!(started < 0.02, "it starts gently: {started}");
        run(&mut lift, 0.3, Lift::EASE_S / 2.0, false);
        let halfway = 0.3 + Lift::HEADROOM_M;
        assert!((lift.now() - halfway / 2.0).abs() < 0.04, "{}", lift.now());
        run(&mut lift, 0.3, Lift::EASE_S, false);
        assert!((lift.now() - halfway).abs() < 1e-4, "{}", lift.now());

        // A little lower, or a short sit-up, keeps it where it is.
        run(&mut lift, 0.25, 5.0, false);
        run(&mut lift, 0.0, Lift::FALL_AFTER_S * 0.9, false);
        assert!((lift.now() - halfway).abs() < 1e-4);
        run(&mut lift, 0.0, 0.4 + Lift::EASE_S, false);
        assert_eq!(lift.now(), 0.0, "then it comes down");

        // While the wearer works the menu, it stays.
        run(&mut lift, 0.3, 3.0, true);
        assert_eq!(lift.now(), 0.0);
        run(&mut lift, 2.0, 2.0, false);
        assert_eq!(lift.now(), most, "never above the most");

        lift.snap(0.2, most);
        assert_eq!(
            lift.now(),
            0.2 + Lift::HEADROOM_M,
            "placed, it is there at once"
        );
        lift.snap(0.0, most);
        assert_eq!(lift.now(), 0.0);
    }

    #[test]
    fn a_lift_comes_all_the_way_down_however_small() {
        let dt = 1.0 / 90.0;
        let mut lift = Lift::default();
        for _ in 0..(2.0 / dt) as u32 {
            lift.follow(0.03, 1.0, dt, false);
        }
        assert!((lift.now() - 0.03 - Lift::HEADROOM_M).abs() < 1e-4);
        for _ in 0..((Lift::FALL_AFTER_S + Lift::EASE_S + 0.1) / dt) as u32 {
            lift.follow(0.0, 1.0, dt, false);
        }
        assert_eq!(lift.now(), 0.0);

        lift.snap(0.3, 1.0);
        for _ in 0..((Lift::EASE_S + 0.1) / dt) as u32 {
            lift.ease_to(0.0, 1.0, dt);
        }
        assert_eq!(lift.now(), 0.0, "the seats gone, it eases down at once");
    }

    #[test]
    fn a_nod_or_a_tilt_leaves_the_level_eyes_where_they_were() {
        let neck = Vec3::new(0.3, 1.1, -0.2);
        let eyes = |orientation: Quat| {
            [-0.032, 0.032].map(|x| neck + orientation * (NECK_TO_EYES_M + Vec3::X * x))
        };
        let turned = Quat::from_rotation_y(0.7);
        let level = eyes(turned);
        for nod in [-1.2f32, -0.5, 0.4] {
            for tilt in [-0.3f32, 0.0, 0.3] {
                let head = turned * Quat::from_rotation_x(nod) * Quat::from_rotation_z(tilt);
                let seen = level_eyes(&eyes(head), head);
                for (seen, level) in seen.iter().zip(level) {
                    assert!(seen.distance(level) < 1e-4, "{nod} {tilt}: {seen} {level}");
                }
            }
        }
    }

    #[test]
    fn the_rows_step_down_to_the_screen_and_up_behind() {
        let hall = Hall::new(&screen_at(1.2, 4, 0));
        assert!(hall.rows_ahead >= 2, "a cinema's wall has rows before it");
        assert_eq!(floor_at(&hall, 0.0), hall.floor_y);
        let mut last = floor_at(&hall, 0.0);
        for row in 1..=hall.rows_ahead {
            let y = floor_at(&hall, -row_z(row));
            assert!(y < last);
            last = y;
        }
        assert!(floor_at(&hall, hall.front_z + 0.1) <= last);
        assert!(floor_at(&hall, PITCH_M) > hall.floor_y);
        assert_eq!(
            floor_at(&hall, hall.back_z),
            floor_at(&hall, row_z(ROWS_BEHIND))
        );
        let small = Hall::new(&screen_at(1.2, 0, 0));
        assert_eq!(small.rows_ahead, 0, "a small screen is a screening room's");
    }

    fn triangles(mesh: &Mesh) -> impl Iterator<Item = [&Vertex; 3]> {
        mesh.indices
            .chunks_exact(3)
            .map(|t| [0, 1, 2].map(|i| &mesh.vertices[t[i] as usize]))
    }

    fn material(v: &Vertex) -> f32 {
        v.info[0]
    }

    #[test]
    fn every_triangle_of_the_hall_has_area_and_faces_the_way_its_normals_do() {
        for size in 0..SIZES.len() {
            for curve in 0..CURVES.len() {
                let mesh = Mesh::new(&screen_at(1.2, size, curve));
                assert_eq!(mesh.indices.len() % 3, 0);
                assert!(
                    mesh.indices
                        .iter()
                        .all(|&i| (i as usize) < mesh.vertices.len())
                );
                for [a, b, c] in triangles(&mesh) {
                    let p = [a, b, c].map(|v| Vec3::from_array(v.position));
                    let turn = (p[1] - p[0]).cross(p[2] - p[0]);
                    assert!(turn.length() > 1e-9, "size {size} curve {curve}: {p:?}");
                    for v in [a, b, c] {
                        let normal = Vec3::from_array(v.normal);
                        assert!((normal.length() - 1.0).abs() < 1e-4);
                        // Within a rounded edge the normals turn by a step across a triangle.
                        assert!(turn.normalize().dot(normal) > 0.5, "{p:?} {normal}");
                    }
                    assert!(material(a) == material(b) && material(b) == material(c));
                }
            }
        }
    }

    #[test]
    fn the_hall_stands_within_its_walls_and_the_screen_where_it_was_placed() {
        for eyes in [1.05, 1.6] {
            for size in 0..SIZES.len() {
                for curve in 0..CURVES.len() {
                    let screen = screen_at(eyes, size, curve);
                    let hall = Hall::new(&screen);
                    let mesh = Mesh::new(&screen);
                    let screen_material = Material::Screen as i32 as f32;
                    let (inside, on_screen): (Vec<&Vertex>, Vec<&Vertex>) = mesh
                        .vertices
                        .iter()
                        .partition(|v| material(v) != screen_material);
                    for v in inside {
                        let [x, y, z] = v.position;
                        assert!(x.abs() <= hall.half_width_m + 1e-4, "{v:?}");
                        assert!((hall.pit_y - 1e-4..=hall.ceiling_y + 1e-4).contains(&y));
                        assert!((hall.front_z - 1e-4..=hall.back_z + 1e-4).contains(&z));
                    }
                    let (width, height) = screen.size_m;
                    let mut across = (f32::INFINITY, f32::NEG_INFINITY);
                    for v in &on_screen {
                        let p = Vec3::from_array(v.position);
                        assert!((p.y - screen.middle_y).abs() <= height / 2.0 + 1e-4);
                        match screen.radius_m {
                            Some(r) => {
                                let centre = Vec3::new(0.0, p.y, r - screen.distance_m);
                                assert!((p.distance(centre) - r).abs() < 1e-3, "{p}");
                                let angle = p.x.atan2(centre.z - p.z) * r;
                                across = (across.0.min(angle), across.1.max(angle));
                            }
                            None => {
                                assert!((p.z + screen.distance_m).abs() < 1e-5);
                                across = (across.0.min(p.x), across.1.max(p.x));
                            }
                        }
                    }
                    assert!((across.0 + width / 2.0).abs() < 1e-3, "{across:?} {width}");
                    assert!((across.1 - width / 2.0).abs() < 1e-3);
                    let hall_triangles = mesh.indices[..mesh.hall_indices].chunks(3);
                    assert!(
                        hall_triangles
                            .flatten()
                            .all(|&i| { material(&mesh.vertices[i as usize]) != screen_material })
                    );
                    assert!(
                        mesh.indices[mesh.hall_indices..]
                            .iter()
                            .all(|&i| material(&mesh.vertices[i as usize]) == screen_material)
                    );
                }
            }
        }
    }

    #[test]
    fn the_seats_stand_in_the_rows_the_lift_keeps_clear_of() {
        for size in 0..SIZES.len() {
            for curve in 0..CURVES.len() {
                let screen = screen_at(1.2, size, curve);
                let hall = Hall::new(&screen);
                let mesh = Mesh::new(&screen);
                let last = Mesh::seats_in_a_row(&hall);
                let seat_material = Material::Seat as i32 as f32;
                let seats: Vec<_> = mesh
                    .vertices
                    .iter()
                    .filter(|v| material(v) == seat_material)
                    .collect();
                for row in -(hall.rows_ahead as i32)..=ROWS_BEHIND as i32 {
                    let floor = hall.level(row);
                    let backs = row as f32 * PITCH_M + SEAT_BACK_M;
                    for seat in -last..=last {
                        let x = seat as f32 * SEAT_W_M;
                        let own: Vec<_> = seats
                            .iter()
                            .filter(|v| v.info[1] == row as f32)
                            .filter(|v| (v.position[0] - x).abs() < SEAT_W_M / 2.0 - 0.04)
                            .collect();
                        let top = own.iter().map(|v| v.position[1]).fold(f32::MIN, f32::max);
                        let bottom = own.iter().map(|v| v.position[1]).fold(f32::MAX, f32::min);
                        assert!(bottom >= floor - 1e-4, "on its floor");
                        if row == 0 && seat == 0 {
                            assert!(own.is_empty(), "the wearer's own seat is left out");
                            continue;
                        }
                        assert!((top - (floor + SEAT_TOP_M)).abs() < 1e-4, "{row} {seat}");
                        // The back's top edge, front and rear, as the lift takes it.
                        let crest = own.iter().filter(|v| v.position[1] > top - 1e-3);
                        for v in crest {
                            let z = v.position[2] - backs;
                            assert!(
                                (BACK_TOP_Z_M[0] - 1e-3..=BACK_TOP_Z_M[1] + 1e-3).contains(&z),
                                "{row} {seat}: {z}"
                            );
                        }
                        let near = own.iter().map(|v| v.position[2]).fold(f32::MAX, f32::min);
                        assert!(near > backs - PITCH_M / 2.0, "within its row");
                        let reach = own.iter().map(|v| v.position[0].abs()).fold(0.0, f32::max);
                        assert!(reach <= hall.seats_half_width_m + SEAT_W_M);
                    }
                }
                let parts_per_row = (2 * last + 1) * 3 + 2 * last + 2;
                let rows = hall.rows_ahead as i32 + 1 + ROWS_BEHIND as i32;
                let boxes = rows * parts_per_row - 3;
                // Each part's six faces are grids of (2 steps + 2) squared corners.
                let corners = |part: &Part| 6 * (2 * part.steps + 2).pow(2) as i32;
                let expected =
                    rows * (2 * last + 1) * (corners(&BACK) + corners(&CUSHION) + corners(&BASE))
                        - corners(&BACK)
                        - corners(&CUSHION)
                        - corners(&BASE)
                        + rows * (2 * last + 2) * corners(&ARM);
                assert_eq!(seats.len() as i32, expected, "{boxes} parts");
            }
        }
    }

    #[test]
    fn the_hall_is_light_enough_to_draw_every_frame() {
        let mut most = 0;
        for size in 0..SIZES.len() {
            for curve in 0..CURVES.len() {
                let mesh = Mesh::new(&screen_at(1.2, size, curve));
                most = most.max(mesh.indices.len() / 3);
            }
        }
        assert!(most < 250_000, "{most} triangles");
        assert!(most > 20_000, "{most} triangles: the seats are rounded");
    }

    #[test]
    fn the_screen_goes_over_the_hall_while_frames_are_missed() {
        let period = 11_111_111;
        assert!(!missed_frame(period, Some(0), period));
        assert!(!missed_frame(period, None, period));
        assert!(missed_frame(2 * period, Some(0), period));
        let mut underlay = Underlay::default();
        assert!(underlay.frame(false, 0.011));
        assert!(!underlay.frame(true, 0.022));
        let mut held = 0.0;
        while !underlay.frame(false, 0.011) {
            held += 0.011;
            assert!(held < Underlay::ON_TIME_S + 0.05);
        }
        assert!(held > Underlay::ON_TIME_S - 0.05);
        assert!(!underlay.frame(true, 0.022));
    }

    #[test]
    fn a_risen_screen_keeps_its_hall() {
        let screen = screen_at(1.2, 3, 2);
        let key = MeshKey::new(&screen);
        let mut risen = screen;
        for step in 1..=400 {
            risen = risen.lifted(step as f32 * 0.00173);
            assert_eq!(MeshKey::new(&risen), key, "at {} m", risen.lift_m);
            assert_eq!(risen.placed(), screen);
        }
        assert_ne!(MeshKey::new(&screen), MeshKey::new(&screen_at(1.2, 4, 2)));
    }

    #[test]
    fn the_hall_frame_maps_to_the_tracking_space_as_to_hall_maps_back() {
        let screen = screen_at(1.4, 2, 1);
        let m = Mesh::to_tracking(&screen);
        for p in [Vec3::new(0.3, 1.0, -2.0), Vec3::new(-1.0, 0.2, 0.5)] {
            let world = Vec3::new(
                m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
                m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
                m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
            );
            assert!(to_hall(&screen, world).distance(p) < 1e-4);
        }
    }

    #[test]
    fn an_eye_sees_the_hall_where_it_stands() {
        let screen = screen_at(1.2, 3, 2);
        let head = screen.anchor;
        let clip = Mat4::from_cols_array(&eye_clip(&screen, &head, [-1.0, 1.0, -0.8, 1.2]));
        let ndc = |p: Vec3| {
            let c = clip * p.extend(1.0);
            (c.truncate() / c.w, c.w)
        };
        // Straight ahead, level: the middle across, and a fifth of the way down from the middle.
        let (ahead, w) = ndc(Vec3::new(0.0, 1.2, -3.0));
        assert!(
            ahead.x.abs() < 1e-4 && (ahead.y + 0.2).abs() < 1e-4,
            "{ahead}"
        );
        assert!((w - 3.0).abs() < 1e-4 && (-1.0..1.0).contains(&ahead.z));
        let (right, _) = ndc(Vec3::new(3.0, 1.2, -3.0));
        assert!(
            (right.x - 1.0).abs() < 1e-4,
            "the right edge of a 45 degree half field"
        );
        let (near, _) = ndc(Vec3::new(0.0, 1.2, -NEAR_M));
        assert!((near.z + 1.0).abs() < 1e-4);
        assert!(ndc(Vec3::new(0.0, 1.2, 1.0)).1 < 0.0, "behind the eye");
    }

    #[test]
    fn the_screens_lights_lie_on_its_surface() {
        for curve in 0..CURVES.len() {
            let screen = screen_at(1.2, 3, curve).lifted(0.2);
            let (at, facing) = screen_lights(&screen);
            let (width, height) = screen.size_m;
            for i in 0..3 {
                let p = Vec3::new(at[i][0], at[i][1], at[i][2]);
                assert!((p.y - screen.middle_y).abs() < 1e-5);
                assert!((at[i][3] - width * height / 3.0).abs() < 1e-4);
                let n = Vec3::new(facing[i][0], facing[i][1], facing[i][2]);
                assert!((n.length() - 1.0).abs() < 1e-5 && n.z > 0.5);
                if let Some(r) = screen.radius_m {
                    let centre = Vec3::new(0.0, p.y, r - screen.distance_m);
                    assert!((p.distance(centre) - r).abs() < 1e-3);
                }
            }
            assert!(at[1][0].abs() < 1e-5 && at[0][0] < 0.0 && at[2][0] > 0.0);
        }
    }

    #[test]
    fn a_floor_the_runtime_does_not_know_goes_below_the_eyes() {
        let hall = Hall::new(&screen_at(0.0, 1, 0));
        assert!((hall.floor_y + SEATED_EYES_M).abs() < 1e-5);
    }
}
