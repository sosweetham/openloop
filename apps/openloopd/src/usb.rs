//! Quests on the Mac's USB, read from the I/O Registry: the devices with Meta's `idVendor`, and
//! the USB device under a network interface (docs/ARCHITECTURE.md § Transports, § Control API).
//! Read-only; nothing here talks to a device.

use std::ffi::{CStr, CString, c_char, c_void};

/// Meta's USB vendor ID.
const META_VENDOR: i32 = 0x2833;

/// A Quest on USB, as the registry describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsbQuest {
    /// The device's USB serial number, which is also its adb serial.
    pub serial: Option<String>,
    pub product: Option<String>,
}

type CFTypeRef = *const c_void;
type IoObject = u32;

const K_IO_MAIN_PORT_DEFAULT: u32 = 0;
const K_IO_REGISTRY_ITERATE_RECURSIVELY: u32 = 1;
const K_IO_REGISTRY_ITERATE_PARENTS: u32 = 2;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT32_TYPE: isize = 3;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOBSDNameMatching(main_port: u32, options: u32, bsd_name: *const c_char) -> *mut c_void;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> IoObject;
    fn IOServiceGetMatchingServices(
        main_port: u32,
        matching: *mut c_void,
        existing: *mut IoObject,
    ) -> i32;
    fn IOIteratorNext(iterator: IoObject) -> IoObject;
    fn IORegistryEntrySearchCFProperty(
        entry: IoObject,
        plane: *const c_char,
        key: CFTypeRef,
        allocator: CFTypeRef,
        options: u32,
    ) -> CFTypeRef;
    fn IOObjectRelease(object: IoObject) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: CFTypeRef,
        text: *const c_char,
        encoding: u32,
    ) -> CFTypeRef;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFStringGetCString(string: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32)
    -> u8;
    fn CFRelease(cf: CFTypeRef);
}

/// The property `key` of `entry`, or of the nearest entry above it that has one, as a CF
/// object the caller releases; null if none has it.
///
/// # Safety
///
/// `entry` is a live registry entry.
unsafe fn search(entry: IoObject, key: &CStr, parents: bool) -> CFTypeRef {
    // SAFETY: a NUL-terminated key; the CFString made from it is released here.
    unsafe {
        let key =
            CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), K_CF_STRING_ENCODING_UTF8);
        if key.is_null() {
            return std::ptr::null();
        }
        let options = if parents {
            K_IO_REGISTRY_ITERATE_RECURSIVELY | K_IO_REGISTRY_ITERATE_PARENTS
        } else {
            0
        };
        let property = IORegistryEntrySearchCFProperty(
            entry,
            c"IOService".as_ptr(),
            key,
            std::ptr::null(),
            options,
        );
        CFRelease(key);
        property
    }
}

/// `property` as an `i32`, releasing it.
///
/// # Safety
///
/// `property` is null or a CF object the caller owns.
unsafe fn take_number(property: CFTypeRef) -> Option<i32> {
    if property.is_null() {
        return None;
    }
    let mut value: i32 = 0;
    // SAFETY: the value is read only once the object is known to be a CFNumber; it is released
    // once, here.
    unsafe {
        let read = CFGetTypeID(property) == CFNumberGetTypeID()
            && CFNumberGetValue(
                property,
                K_CF_NUMBER_SINT32_TYPE,
                (&mut value as *mut i32).cast(),
            ) != 0;
        CFRelease(property);
        read.then_some(value)
    }
}

/// `property` as a `String`, releasing it.
///
/// # Safety
///
/// `property` is null or a CF object the caller owns.
unsafe fn take_string(property: CFTypeRef) -> Option<String> {
    if property.is_null() {
        return None;
    }
    let mut buffer = [0 as c_char; 256];
    // SAFETY: the text is read only once the object is known to be a CFString, into a buffer of
    // the size given, which CFStringGetCString NUL-terminates on success; released once, here.
    unsafe {
        let read = CFGetTypeID(property) == CFStringGetTypeID()
            && CFStringGetCString(
                property,
                buffer.as_mut_ptr(),
                buffer.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            ) != 0;
        CFRelease(property);
        read.then(|| {
            CStr::from_ptr(buffer.as_ptr())
                .to_string_lossy()
                .into_owned()
        })
    }
}

/// The first of `keys` that `entry` (or, with `parents`, an entry above it) has, as a string.
///
/// # Safety
///
/// `entry` is a live registry entry.
unsafe fn string_property(entry: IoObject, keys: &[&CStr], parents: bool) -> Option<String> {
    // SAFETY: the caller's entry; each property found is owned and released by take_string.
    keys.iter()
        .find_map(|key| unsafe { take_string(search(entry, key, parents)) })
        .filter(|text| !text.is_empty())
}

/// The serial-number keys IOUSBHostDevice publishes, newest first.
const SERIAL_KEYS: [&CStr; 2] = [c"kUSBSerialNumberString", c"USB Serial Number"];
const PRODUCT_KEYS: [&CStr; 2] = [c"kUSBProductString", c"USB Product Name"];

/// The registry entry of the interface `bsd_name`, released by the caller.
fn interface(bsd_name: &str) -> Option<IoObject> {
    let name = CString::new(bsd_name).ok()?;
    // SAFETY: a NUL-terminated name; the dictionary returned is consumed by
    // IOServiceGetMatchingService, which takes ownership of one reference even on failure.
    let service = unsafe {
        let matching = IOBSDNameMatching(K_IO_MAIN_PORT_DEFAULT, 0, name.as_ptr());
        if matching.is_null() {
            return None;
        }
        IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching)
    };
    (service != 0).then_some(service)
}

/// Whether the USB device under the interface `bsd_name` is Meta's.
pub fn is_quest(bsd_name: &str) -> bool {
    let Some(service) = interface(bsd_name) else {
        return false;
    };
    // SAFETY: a live entry, released once after the search.
    let vendor = unsafe {
        let vendor = take_number(search(service, c"idVendor", true));
        IOObjectRelease(service);
        vendor
    };
    vendor == Some(META_VENDOR)
}

/// The serial number of the USB device under the interface `bsd_name`.
pub fn serial_under(bsd_name: &str) -> Option<String> {
    let service = interface(bsd_name)?;
    // SAFETY: a live entry, released once after the search.
    unsafe {
        let serial = string_property(service, &SERIAL_KEYS, true);
        IOObjectRelease(service);
        serial
    }
}

/// Every USB device of Meta's attached to the Mac.
pub fn quests() -> Vec<UsbQuest> {
    let mut found = Vec::new();
    let mut iterator: IoObject = 0;
    // SAFETY: a NUL-terminated class name; IOServiceGetMatchingServices consumes the dictionary
    // whatever it returns, and the iterator it fills is released below.
    let status = unsafe {
        let matching = IOServiceMatching(c"IOUSBHostDevice".as_ptr());
        if matching.is_null() {
            return found;
        }
        IOServiceGetMatchingServices(K_IO_MAIN_PORT_DEFAULT, matching, &mut iterator)
    };
    if status != 0 || iterator == 0 {
        return found;
    }
    loop {
        // SAFETY: a live iterator; each entry it returns is released once, below.
        let device = unsafe { IOIteratorNext(iterator) };
        if device == 0 {
            break;
        }
        // SAFETY: a live entry, released once after its properties are read.
        unsafe {
            if take_number(search(device, c"idVendor", false)) == Some(META_VENDOR) {
                found.push(UsbQuest {
                    serial: string_property(device, &SERIAL_KEYS, false),
                    product: string_property(device, &PRODUCT_KEYS, false),
                });
            }
            IOObjectRelease(device);
        }
    }
    // SAFETY: the iterator made above, released once.
    unsafe { IOObjectRelease(iterator) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_macs_own_interfaces_are_not_quests() {
        for name in ["lo0", "en0", "nonexistent0"] {
            assert!(!is_quest(name), "{name}");
        }
        assert_eq!(serial_under("nonexistent0"), None);
    }
}
