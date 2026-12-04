//! The sysfs side of `usb`: a USB device is a folder under `/sys/bus/usb/devices` with
//! `idVendor`, `serial` and `product` files, and a network interface's `device` link leads to the
//! USB interface it runs on, a folder inside its device's.

use std::fs;
use std::path::{Path, PathBuf};

use super::{META_VENDOR, UsbQuest};

const USB_DEVICES: &str = "/sys/bus/usb/devices";

fn attribute(device: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(device.join(name)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn is_metas(device: &Path) -> bool {
    attribute(device, "idVendor").and_then(|id| i32::from_str_radix(&id, 16).ok())
        == Some(META_VENDOR)
}

/// The USB device the interface `name` runs on: the nearest folder above its `device` link
/// that has an `idVendor`.
fn device_under(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return None;
    }
    let mut dir = fs::canonicalize(Path::new("/sys/class/net").join(name).join("device")).ok()?;
    while dir.starts_with("/sys/devices") {
        if dir.join("idVendor").is_file() {
            return Some(dir);
        }
        dir.pop();
    }
    None
}

/// Whether the USB device under the interface `name` is Meta's.
pub fn is_quest(name: &str) -> bool {
    device_under(name).is_some_and(|device| is_metas(&device))
}

/// The serial number of the USB device under the interface `name`.
pub fn serial_under(name: &str) -> Option<String> {
    attribute(&device_under(name)?, "serial")
}

/// Every USB device of Meta's attached to this computer.
pub fn quests() -> Vec<UsbQuest> {
    let Ok(entries) = fs::read_dir(USB_DEVICES) else {
        return Vec::new();
    };
    let mut found: Vec<UsbQuest> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|device| is_metas(device))
        .map(|device| UsbQuest {
            serial: attribute(&device, "serial"),
            product: attribute(&device, "product"),
        })
        .collect();
    found.sort_by(|a, b| a.serial.cmp(&b.serial));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computers_own_interfaces_are_not_quests() {
        for name in ["lo", "nonexistent0", "../lo", ".", ""] {
            assert!(!is_quest(name), "{name}");
        }
        assert_eq!(serial_under("nonexistent0"), None);
        assert_eq!(serial_under("lo"), None);
    }

    #[test]
    fn a_root_hub_is_no_quest() {
        let hubs: Vec<PathBuf> = fs::read_dir(USB_DEVICES)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|device| {
                device
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("usb"))
            })
            .collect();
        for hub in hubs {
            assert!(!is_metas(&hub), "{}", hub.display());
        }
    }
}
