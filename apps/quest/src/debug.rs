//! Switches for chasing a fault on the headset, read from `debug.openloop.*` system properties
//! (`adb shell setprop debug.openloop.freeze 1`) about once a second and logged as they change
//! (docs/ARCHITECTURE.md § Media). Each is read through an accessor that is cheap enough for any
//! frame.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);

static FREEZE: AtomicBool = AtomicBool::new(false);
static THEATRE: AtomicBool = AtomicBool::new(true);
static MIPS: AtomicBool = AtomicBool::new(false);
static SCREEN_FILTER: AtomicU8 = AtomicU8::new(ScreenFilter::None as u8);

/// What the compositor may do to the screen's layer beyond its bilinear sampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenFilter {
    /// Nothing: the movie's surface is drawn at the display's pixels (`screen::footprint`).
    None = 0,
    /// Supersampling, whatever the GPU load.
    SuperSampling = 1,
    /// Supersampling, which the compositor turns off under GPU load.
    Automatic = 2,
}

impl ScreenFilter {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "" | "none" => Some(Self::None),
            "ss" => Some(Self::SuperSampling),
            "auto" => Some(Self::Automatic),
            _ => None,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::SuperSampling,
            2 => Self::Automatic,
            _ => Self::None,
        }
    }
}

/// `debug.openloop.freeze=1`: the movie's picture stops where it is; its decoder runs on.
pub fn freeze() -> bool {
    FREEZE.load(Ordering::Relaxed)
}

/// `debug.openloop.theatre=0`: no theatre, whatever the wearer chose.
pub fn theatre() -> bool {
    THEATRE.load(Ordering::Relaxed)
}

/// `debug.openloop.mips=1`: the next movie's surface has a mip chain, made after each picture.
pub fn mips() -> bool {
    MIPS.load(Ordering::Relaxed)
}

/// `debug.openloop.screen_filter=none|ss|auto`.
pub fn screen_filter() -> ScreenFilter {
    ScreenFilter::from_u8(SCREEN_FILTER.load(Ordering::Relaxed))
}

/// Reads the switches once [`EVERY`] has passed since the last read.
#[derive(Default)]
pub struct Switches {
    last: Option<Instant>,
    seen: [String; 4],
}

impl Switches {
    pub fn poll(&mut self) {
        if self.last.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.last = Some(Instant::now());
        for (i, name) in ["freeze", "theatre", "mips", "screen_filter"]
            .into_iter()
            .enumerate()
        {
            let value = property(name);
            if value == self.seen[i] {
                continue;
            }
            log::info!("debug.openloop.{name} = {value:?}");
            if !set(name, &value) {
                log::warn!("debug.openloop.{name} cannot be {value:?}; left as it was");
            }
            self.seen[i] = value;
        }
    }
}

/// Takes `value` for switch `name`; false when it is not one of the switch's values. Unset is each
/// switch's default.
fn set(name: &str, value: &str) -> bool {
    let flag = |cell: &AtomicBool, default: bool| {
        let on = match value {
            "" => default,
            "1" | "true" | "on" => true,
            "0" | "false" | "off" => false,
            _ => return false,
        };
        cell.store(on, Ordering::Relaxed);
        true
    };
    match name {
        "freeze" => flag(&FREEZE, false),
        "theatre" => flag(&THEATRE, true),
        "mips" => flag(&MIPS, false),
        "screen_filter" => match ScreenFilter::parse(value) {
            Some(filter) => {
                SCREEN_FILTER.store(filter as u8, Ordering::Relaxed);
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// The system property `debug.openloop.{name}`, empty when unset.
#[cfg(target_os = "android")]
pub fn property(name: &str) -> String {
    let Ok(key) = std::ffi::CString::new(format!("debug.openloop.{name}")) else {
        return String::new();
    };
    let mut value = [0 as libc::c_char; libc::PROP_VALUE_MAX as usize];
    // SAFETY: a NUL-terminated name and a buffer of PROP_VALUE_MAX bytes, as the call requires.
    let n = unsafe { libc::__system_property_get(key.as_ptr(), value.as_mut_ptr()) };
    if n <= 0 {
        return String::new();
    }
    // SAFETY: the call wrote a NUL-terminated value.
    unsafe { std::ffi::CStr::from_ptr(value.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_owned()
}

#[cfg(not(target_os = "android"))]
pub fn property(_name: &str) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_take_their_values_and_go_back_to_their_defaults_when_unset() {
        assert!(set("theatre", "0"));
        assert!(!theatre());
        assert!(set("theatre", ""));
        assert!(theatre());
        assert!(!set("theatre", "maybe"));
        assert!(theatre(), "an unknown value leaves it");
        assert!(set("mips", "1"));
        assert!(mips());
        assert!(set("mips", ""));
        assert!(!mips());
        for (text, filter) in [
            ("ss", ScreenFilter::SuperSampling),
            ("auto", ScreenFilter::Automatic),
            ("none", ScreenFilter::None),
        ] {
            assert!(set("screen_filter", text));
            assert_eq!(screen_filter(), filter);
        }
        assert!(!set("screen_filter", "bicubic"));
        assert!(!set("nonsense", "1"));
    }
}
