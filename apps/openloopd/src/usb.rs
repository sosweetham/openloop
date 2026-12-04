//! Quests on the host's USB: the devices with Meta's `idVendor`, and the USB device under a
//! network interface (docs/ARCHITECTURE.md § Transports, § Control API), from the I/O Registry on
//! macOS and sysfs on Linux. Read-only; nothing here talks to a device.

#[cfg(target_os = "macos")]
mod iokit;
#[cfg(target_os = "linux")]
mod sysfs;

#[cfg(target_os = "macos")]
pub use iokit::{is_quest, quests, serial_under};
#[cfg(target_os = "linux")]
pub use sysfs::{is_quest, quests, serial_under};

/// Meta's USB vendor ID.
const META_VENDOR: i32 = 0x2833;

/// A Quest on USB, as the registry describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbQuest {
    /// The device's USB serial number, which is also its adb serial.
    pub serial: Option<String>,
    pub product: Option<String>,
}
