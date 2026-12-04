//! The cinema hall the theatre environment draws around the screen (docs/ARCHITECTURE.md
//! § Media): its walls, its stepped rows of seats and its floor, laid out from the screen and the
//! wearer's eyes. The hall's frame is the screen's: the wearer's eyes at x = z = 0, the screen
//! ahead down -z, the tracking space's floor at y = 0. Free of Android, so its tests run on the host.

use crate::screen::Layout;

/// From one row of seats to the next.
pub const PITCH_M: f32 = 1.1;
/// The top of a seat's back above its row's floor.
pub const SEAT_TOP_M: f32 = 0.95;
/// A row's seat backs stand this far behind the eyes of those sitting in it.
pub const SEAT_BACK_M: f32 = 0.32;
/// From the side walls to the seats: the aisles.
pub const AISLE_M: f32 = 1.2;
/// The rows behind the wearer.
pub const ROWS_BEHIND: u32 = 3;
const RISE_BEHIND_M: f32 = 0.32;
/// The least and most a row ahead stands below the one behind it.
const RISE_M: (f32, f32) = (0.22, 0.6);
/// A seat's top stays at least this far below the line from the eyes to the screen's bottom: the
/// screen is a layer over the hall, so a seat above that line would show through the picture.
const CLEAR_M: f32 = 0.12;
/// Eyes lower than this are not above a floor the runtime knows (a LOCAL space); the hall's
/// floor goes this far below them instead.
const SEATED_EYES_M: f32 = 1.2;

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
    /// The hall for `screen`, for eyes at its anchor.
    pub fn new(screen: &Layout) -> Self {
        let eyes = screen.anchor.position[1];
        let floor_y = if eyes > 0.9 {
            0.0
        } else {
            eyes - SEATED_EYES_M
        };
        let (width, height) = screen.size_m;
        let distance = screen.distance_m;
        let bottom = screen.middle_y - height / 2.0;
        let top = screen.middle_y + height / 2.0;
        let front_clear = (0.3 * width + 0.6).max(1.3);
        let mut rows_ahead = ((distance - front_clear) / PITCH_M).floor().max(0.0) as u32;
        let rise_m = loop {
            let needed = (1..=rows_ahead)
                .map(|row| {
                    let back_z = -row_z(row) + SEAT_BACK_M;
                    let sight = eyes + (bottom - eyes) * (-back_z / distance);
                    (floor_y + SEAT_TOP_M + CLEAR_M - sight) / row as f32
                })
                .fold(RISE_M.0, f32::max);
            if needed <= RISE_M.1 || rows_ahead == 0 {
                break needed.min(RISE_M.1);
            }
            rows_ahead -= 1;
        };
        let last_row_y = floor_y - rows_ahead as f32 * rise_m;
        let half_width_m = (width / 2.0 + 1.8).max(3.4);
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
            pit_y: last_row_y.min(bottom - 0.3),
            seats_half_width_m: half_width_m - AISLE_M,
        }
    }
}

/// What `theatre.frag` is told of the screen and its hall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniforms {
    /// `u_place`: the hall's origin's x and z, and its forward's x and z.
    pub place: [f32; 4],
    /// `u_screen`: width, height, the middle's height, distance.
    pub screen: [f32; 4],
    /// `u_radius`: 0 for a flat screen.
    pub radius: f32,
    /// `u_room`: the side walls' x, the ceiling's y, the back wall's z, the front wall's z.
    pub room: [f32; 4],
    /// `u_floor`: the wearer's row's floor, each row's rise ahead and behind, the pit's floor.
    pub floor: [f32; 4],
    /// `u_seats`: the rows ahead, and how far from the middle the seats go.
    pub seats: [f32; 2],
}

impl Uniforms {
    pub fn new(screen: &Layout) -> Self {
        let hall = Hall::new(screen);
        let [x, _, z] = screen.anchor.position;
        let forward = screen.forward();
        let (width, height) = screen.size_m;
        Self {
            place: [x, z, forward.x, forward.z],
            screen: [width, height, screen.middle_y, screen.distance_m],
            radius: screen.radius_m.unwrap_or(0.0),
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

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};
    use openloop_protocol::Pose;

    use super::*;
    use crate::screen::{self, SIZES, View};

    /// `theatre.frag`'s `level`, by z.
    fn floor_at(hall: &Hall, z: f32) -> f32 {
        let row = (z / PITCH_M).round();
        if row > 0.0 {
            hall.floor_y + row.min(ROWS_BEHIND as f32) * hall.rise_behind_m
        } else if -row <= hall.rows_ahead as f32 {
            hall.floor_y + row * hall.rise_m
        } else {
            hall.pit_y
        }
    }

    /// The tracking space's `point` in the hall's frame, as `theatre.frag` takes it from
    /// `u_place`.
    fn to_hall(screen: &Layout, point: Vec3) -> Vec3 {
        let [x, z, fx, fz] = Uniforms::new(screen).place;
        let (dx, dz) = (point.x - x, point.z - z);
        Vec3::new(dx * -fz + dz * fx, point.y, -(dx * fx + dz * fz))
    }

    fn screen_at(eyes: f32, size: usize) -> Layout {
        let head = Pose {
            position: [0.4, eyes, -1.0],
            orientation: Quat::from_rotation_y(0.7).to_array(),
        };
        let view = View::default().resized(size as i8 - 1);
        Layout::new(&screen::anchor(&head), view, 16.0 / 9.0, true)
    }

    #[test]
    fn the_hall_frame_puts_the_wearer_at_its_origin_and_the_screen_ahead() {
        let screen = screen_at(1.6, 1);
        let eyes = to_hall(&screen, Vec3::from_array(screen.anchor.position));
        assert!(eyes.x.abs() < 1e-5 && eyes.z.abs() < 1e-5 && (eyes.y - 1.6).abs() < 1e-5);
        let middle = to_hall(&screen, screen.middle());
        assert!(middle.x.abs() < 1e-4 && (middle.z + screen.distance_m).abs() < 1e-4);
    }

    #[test]
    fn no_seat_rises_into_the_picture_and_the_screen_stands_inside_the_hall() {
        for eyes in [1.05, 1.2, 1.6, 1.8] {
            for size in 0..SIZES.len() {
                let screen = screen_at(eyes, size);
                let hall = Hall::new(&screen);
                let (width, height) = screen.size_m;
                let bottom = screen.middle_y - height / 2.0;
                for row in 1..=hall.rows_ahead {
                    let z = -row_z(row) + SEAT_BACK_M;
                    let seat_top = floor_at(&hall, -row_z(row)) + SEAT_TOP_M;
                    let sight = eyes + (bottom - eyes) * (-z / screen.distance_m);
                    assert!(
                        seat_top + CLEAR_M <= sight + 1e-4,
                        "eyes {eyes} size {size} row {row}: seat {seat_top}, sight {sight}"
                    );
                }
                assert!(hall.pit_y < bottom, "the screen clears the floor");
                assert!(hall.ceiling_y > screen.middle_y + height / 2.0);
                assert!(hall.half_width_m > width / 2.0 + 1.0);
                assert!(hall.front_z < -screen.distance_m, "the wall is behind it");
                assert!(hall.seats_half_width_m > 1.0);
            }
        }
    }

    #[test]
    fn the_rows_step_down_to_the_screen_and_up_behind() {
        let hall = Hall::new(&screen_at(1.2, 4));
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
        let small = Hall::new(&screen_at(1.2, 0));
        assert_eq!(small.rows_ahead, 0, "a small screen is a screening room's");
    }

    #[test]
    fn a_floor_the_runtime_does_not_know_goes_below_the_eyes() {
        let hall = Hall::new(&screen_at(0.0, 1));
        assert!((hall.floor_y + SEATED_EYES_M).abs() < 1e-5);
    }
}
