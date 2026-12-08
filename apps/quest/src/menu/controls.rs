//! The screen's controls: its size, its curve and the theatre around it, as two steppers and a
//! switch, on the Playing page for a movie and on the Settings page for photos too
//! (docs/ARCHITECTURE.md § Media).

use super::{BUTTON, Command, DISABLED_INK, HOVER, MUTED, ON, Status, Target, WHITE, contains};
use crate::screen::{CURVES, SIZES, View};
use crate::ui::{Canvas, Rect, Rgba};

/// One of the screen's controls; each stepper has an end of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Control {
    Smaller,
    Larger,
    Flatter,
    Curvier,
    Theatre,
}

/// Where the controls go: the size's stepper, the curve's and the theatre's switch.
#[derive(Clone, Copy)]
pub(super) struct Strip {
    pub size: Rect,
    pub curve: Rect,
    pub theatre: Rect,
    /// Of the corners: half the height for pills.
    pub radius: f32,
}

impl Strip {
    /// Each control with where pointing at it chooses it: a stepper's halves step down and up.
    fn areas(&self) -> [(Control, Rect); 5] {
        let halves = |(x, y, w, h): Rect| ((x, y, w / 2.0, h), (x + w / 2.0, y, w / 2.0, h));
        let (smaller, larger) = halves(self.size);
        let (flatter, curvier) = halves(self.curve);
        [
            (Control::Smaller, smaller),
            (Control::Larger, larger),
            (Control::Flatter, flatter),
            (Control::Curvier, curvier),
            (Control::Theatre, self.theatre),
        ]
    }

    pub fn target_at(&self, at: (f32, f32)) -> Option<Target> {
        self.areas()
            .into_iter()
            .find(|(_, rect)| contains(*rect, at))
            .map(|(control, _)| Target::Screen(control))
    }

    pub fn draw(&self, c: &mut Canvas, status: &Status, hover: Option<Target>, text: f32) {
        let view = status.view;
        let hovered = |control| hover == Some(Target::Screen(control));
        let ends = [
            (
                hovered(Control::Smaller),
                command(Control::Smaller, status).is_some(),
            ),
            (
                hovered(Control::Larger),
                command(Control::Larger, status).is_some(),
            ),
        ];
        stepper(
            c,
            self.size,
            self.radius,
            ("Size", view.size().name),
            ends,
            text,
        );
        let curve = if status.curves {
            view.curve().name
        } else {
            "Flat only"
        };
        let ends = [
            (
                hovered(Control::Flatter),
                command(Control::Flatter, status).is_some(),
            ),
            (
                hovered(Control::Curvier),
                command(Control::Curvier, status).is_some(),
            ),
        ];
        stepper(c, self.curve, self.radius, ("Curve", curve), ends, text);
        let (x, y, w, h) = self.theatre;
        let fill = match (hovered(Control::Theatre), view.theatre()) {
            (true, _) => HOVER,
            (false, true) => ON,
            (false, false) => BUTTON,
        };
        c.rounded_rect(x, y, w, h, self.radius, fill);
        let on = if view.theatre() { "On" } else { "Off" };
        let name_ink = if fill == BUTTON { MUTED } else { LIGHT };
        label(
            c,
            self.theatre,
            ("Theatre", on),
            text,
            w - 24.0,
            [name_ink, WHITE],
        );
    }
}

const LIGHT: Rgba = [214, 226, 236, 255];

/// `name` and `value` in the middle of `rect`, `inks` theirs: on one line in a low button, the
/// name small above the value in a tall one.
fn label(
    c: &mut Canvas,
    (x, y, w, h): Rect,
    (name, value): (&str, &str),
    text: f32,
    room: f32,
    [name_ink, value_ink]: [Rgba; 2],
) {
    let middle = x + w / 2.0;
    if h < 80.0 {
        let line = format!("{name} · {value}");
        c.text_centred(
            middle,
            y + h / 2.0 + text * 0.36,
            text,
            room,
            &line,
            value_ink,
        );
        return;
    }
    let small = text * 0.68;
    let top = y + (h - small - text - 4.0) / 2.0;
    c.text_centred(middle, top + small * 0.8, small, room, name, name_ink);
    c.text_centred(
        middle,
        top + small + 4.0 + text * 0.8,
        text,
        room,
        value,
        value_ink,
    );
}

/// A button with `label` in its middle and a round − and + at its ends, each
/// `(hovered, enabled)`.
fn stepper(
    c: &mut Canvas,
    (x, y, w, h): Rect,
    radius: f32,
    text_of: (&str, &str),
    ends: [(bool, bool); 2],
    text: f32,
) {
    c.rounded_rect(x, y, w, h, radius, BUTTON);
    let inset = (h * 0.1).max(5.0);
    let d = (h - 2.0 * inset).min(60.0);
    let inset = (h - d) / 2.0;
    let enabled = ends.iter().any(|&(_, on)| on);
    for (i, (hovered, on)) in ends.into_iter().enumerate() {
        let bx = if i == 0 { x + inset } else { x + w - inset - d };
        let (fill, ink) = match (hovered && on, on) {
            (true, _) => (HOVER, WHITE),
            (false, true) => ([58, 64, 76, 255], WHITE),
            (false, false) => ([36, 40, 48, 255], DISABLED_INK),
        };
        c.rounded_rect(bx, y + inset, d, d, d / 2.0, fill);
        let (mx, my) = (bx + d / 2.0, y + h / 2.0);
        let (arm, stroke) = (d * 0.2, (d * 0.07).max(2.5));
        c.rounded_rect(
            mx - arm,
            my - stroke / 2.0,
            2.0 * arm,
            stroke,
            stroke / 2.0,
            ink,
        );
        if i == 1 {
            c.rounded_rect(
                mx - stroke / 2.0,
                my - arm,
                stroke,
                2.0 * arm,
                stroke / 2.0,
                ink,
            );
        }
    }
    let ink = if enabled { WHITE } else { MUTED };
    let room = w - 2.0 * (d + inset) - 12.0;
    label(c, (x, y, w, h), text_of, text, room, [MUTED, ink]);
}

/// What choosing `control` asks for: the next view, unless it is at its end.
pub(super) fn command(control: Control, status: &Status) -> Option<Command> {
    let view = status.view;
    let next = match control {
        Control::Smaller => view.resized(-1),
        Control::Larger => view.resized(1),
        Control::Flatter if status.curves => view.bent(-1),
        Control::Curvier if status.curves => view.bent(1),
        Control::Flatter | Control::Curvier => view,
        Control::Theatre => view.with_theatre(!view.theatre()),
    };
    (next != view).then_some(Command::Screen(next))
}

pub(super) fn hint(control: Control, status: &Status) -> String {
    let view = status.view;
    let next = match command(control, status) {
        Some(Command::Screen(next)) => next,
        _ => view,
    };
    match control {
        Control::Smaller | Control::Larger if next == view => {
            let end = if control == Control::Smaller {
                SIZES[0].name
            } else {
                SIZES[SIZES.len() - 1].name
            };
            format!("{end} is the end of the sizes")
        }
        Control::Smaller => format!("A smaller screen, nearer: {}", next.size().name),
        Control::Larger => format!("A larger screen, further away: {}", next.size().name),
        Control::Flatter | Control::Curvier if !status.curves => {
            "This headset's runtime shows only flat screens".to_owned()
        }
        Control::Flatter | Control::Curvier if next == view => {
            let end = if control == Control::Flatter {
                CURVES[0].name
            } else {
                CURVES[CURVES.len() - 1].name
            };
            format!("{end} is the end of the curves")
        }
        Control::Flatter => format!("Bend the screen less: {}", next.curve().name),
        Control::Curvier => format!("Bend the screen around you more: {}", next.curve().name),
        Control::Theatre if view.theatre() => "Take the cinema hall away".to_owned(),
        Control::Theatre if status.passthrough => {
            "Sit in a dark cinema hall, once passthrough is off".to_owned()
        }
        Control::Theatre => "Sit in a dark cinema hall while it shows".to_owned(),
    }
}

/// The view the thumbstick's `up` steps to with the menu closed, when it changes.
pub(super) fn resized(view: View, up: i8) -> Option<Command> {
    let next = view.resized(up);
    (next != view).then_some(Command::Screen(next))
}
