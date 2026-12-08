//! Finds the host's end of the headset's USB network: the interface the CDC-NCM driver makes for
//! a Quest that asked for USB networking, and this host's link-local address on it
//! (docs/ARCHITECTURE.md § Transports). A Quest is told from other USB Ethernet by the
//! `idVendor` of the USB device under the interface (`usb`).

use std::collections::HashMap;
use std::ffi::CStr;
use std::io;
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use openloop_stream::{Interfaces, Scoped};

use crate::log;
use crate::usb::is_quest;

/// One IPv6 address of one interface, as `getifaddrs` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub index: u32,
    pub running: bool,
    pub ip: Ipv6Addr,
    pub scope_id: u32,
}

/// `candidate`'s link-local address and its scope, or `None` if it is not link-local.
fn link_local(candidate: &Candidate) -> Option<Scoped> {
    let mut octets = candidate.ip.octets();
    if octets[0] != 0xfe || octets[1] & 0xc0 != 0x80 {
        return None;
    }
    let mut scope_id = candidate.scope_id;
    // The KAME stack embeds a link-local address's scope in bytes 2-3 inside the kernel; a
    // sockaddr that still carries it has a zero sin6_scope_id.
    let embedded = u16::from_be_bytes([octets[2], octets[3]]);
    if embedded != 0 {
        if scope_id == 0 {
            scope_id = u32::from(embedded);
        }
        octets[2] = 0;
        octets[3] = 0;
    }
    if scope_id == 0 {
        scope_id = candidate.index;
    }
    Some(Scoped {
        ip: Ipv6Addr::from(octets),
        scope_id,
    })
}

/// Where a Quest's USB network can appear: an Ethernet interface (`en*`) on macOS; on Linux any
/// interface, which the kernel or udev may name `usb0`, `enp0s20f0u2` or `enx…`.
fn may_be_quest(name: &str) -> bool {
    !cfg!(target_os = "macos") || name.starts_with("en")
}

/// The first running link-local address on a Quest's interface: the interface named `forced`,
/// whatever it is, or else one `may_be_quest` that `is_quest` accepts.
pub fn pick(
    candidates: &[Candidate],
    forced: Option<&str>,
    mut is_quest: impl FnMut(&str, u32) -> bool,
) -> Option<(String, Scoped)> {
    candidates.iter().find_map(|c| {
        if !c.running {
            return None;
        }
        let scoped = link_local(c)?;
        let ours = match forced {
            Some(name) => c.name == name,
            None => may_be_quest(&c.name) && is_quest(&c.name, c.index),
        };
        ours.then(|| (c.name.clone(), scoped))
    })
}

/// The headset's USB-network interface, followed for `NcmTransport`.
pub struct QuestInterfaces {
    forced: Option<String>,
    /// Whether each interface, by name and index, is a Quest's, so the I/O Registry is asked
    /// only when the set of interfaces changes.
    verdicts: HashMap<(String, u32), bool>,
    last: Option<(String, Scoped)>,
    /// The last address a bind failed on, so each is reported once.
    failed: Option<Scoped>,
    present: Arc<AtomicBool>,
    current: Arc<Mutex<Option<String>>>,
}

impl QuestInterfaces {
    /// `forced` names the interface to use without checking it is a Quest's, for tests.
    pub fn new(forced: Option<String>) -> Self {
        Self {
            forced,
            verdicts: HashMap::new(),
            last: None,
            failed: None,
            present: Arc::default(),
            current: Arc::default(),
        }
    }

    /// Whether the headset's USB network is up now.
    pub fn present(&self) -> Arc<AtomicBool> {
        self.present.clone()
    }

    /// The name of the interface the headset's USB network is on now.
    pub fn current(&self) -> Arc<Mutex<Option<String>>> {
        self.current.clone()
    }

    fn choose(
        &mut self,
        candidates: &[Candidate],
        mut is_quest: impl FnMut(&str) -> bool,
    ) -> Option<Scoped> {
        self.verdicts.retain(|(name, index), _| {
            candidates
                .iter()
                .any(|c| c.name == *name && c.index == *index)
        });
        let verdicts = &mut self.verdicts;
        let found = pick(candidates, self.forced.as_deref(), |name, index| {
            *verdicts
                .entry((name.to_owned(), index))
                .or_insert_with(|| is_quest(name))
        });
        if found != self.last {
            match &found {
                Some((name, at)) => log!("Quest USB network on {name} ({}%{name})", at.ip),
                None => log!("Quest USB network gone"),
            }
            self.present.store(found.is_some(), Ordering::Release);
            *self.current.lock().unwrap_or_else(PoisonError::into_inner) =
                found.as_ref().map(|(name, _)| name.clone());
            self.last = found.clone();
        }
        found.map(|(_, at)| at)
    }

    fn name(&self) -> &str {
        self.last.as_ref().map_or("?", |(name, _)| name)
    }
}

impl Interfaces for QuestInterfaces {
    fn find(&mut self) -> Option<Scoped> {
        let candidates = match addresses() {
            Ok(candidates) => candidates,
            Err(e) => {
                log!("cannot list network interfaces: {e}");
                Vec::new()
            }
        };
        self.choose(&candidates, is_quest)
    }

    fn bound(&mut self, result: Result<SocketAddrV6, &io::Error>) {
        match result {
            Ok(at) => {
                self.failed = None;
                log!(
                    "headset USB-network listener on [{}%{}]:{}",
                    at.ip(),
                    self.name(),
                    at.port()
                );
            }
            Err(e) => {
                let at = self.last.as_ref().map(|(_, at)| *at);
                if at.is_some() && at != self.failed {
                    self.failed = at;
                    log!(
                        "cannot listen on the headset's USB network yet ({e}); retrying every second"
                    );
                }
            }
        }
    }
}

/// Every IPv6 address of every interface.
fn addresses() -> io::Result<Vec<Candidate>> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: a valid out pointer; the list is freed below.
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut out = Vec::new();
    let mut at = list;
    while !at.is_null() {
        // SAFETY: getifaddrs returns a valid linked list until freeifaddrs.
        let entry = unsafe { &*at };
        at = entry.ifa_next;
        if entry.ifa_addr.is_null() || entry.ifa_name.is_null() {
            continue;
        }
        // SAFETY: ifa_addr is a valid sockaddr.
        if i32::from(unsafe { (*entry.ifa_addr).sa_family }) != libc::AF_INET6 {
            continue;
        }
        // SAFETY: an AF_INET6 sockaddr is a sockaddr_in6.
        let addr = unsafe { &*entry.ifa_addr.cast::<libc::sockaddr_in6>() };
        // SAFETY: ifa_name is a NUL-terminated string.
        let name = unsafe { CStr::from_ptr(entry.ifa_name) };
        let running = (libc::IFF_UP | libc::IFF_RUNNING) as u32;
        out.push(Candidate {
            name: name.to_string_lossy().into_owned(),
            // SAFETY: a NUL-terminated name.
            index: unsafe { libc::if_nametoindex(name.as_ptr()) },
            running: entry.ifa_flags & running == running,
            ip: Ipv6Addr::from(addr.sin6_addr.s6_addr),
            scope_id: addr.sin6_scope_id,
        });
    }
    // SAFETY: the list getifaddrs returned, freed once.
    unsafe { libc::freeifaddrs(list) };
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str, index: u32, ip: &str, scope_id: u32) -> Candidate {
        Candidate {
            name: name.into(),
            index,
            running: true,
            ip: ip.parse().unwrap(),
            scope_id,
        }
    }

    fn scoped(ip: &str, scope_id: u32) -> Scoped {
        Scoped {
            ip: ip.parse().unwrap(),
            scope_id,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_quests_running_link_local_address_is_picked() {
        let mut down = candidate("enp0s20f0u1", 15, "fe80::1:2", 15);
        down.running = false;
        let candidates = [
            candidate("lo", 1, "::1", 0),
            candidate("wlan0", 3, "fe80::3", 3),
            down,
            candidate("enp0s20f0u2", 16, "2001:db8::7", 0),
            candidate("enp0s20f0u2", 16, "fe80::aa:bb", 16),
        ];
        let mut asked = Vec::new();
        let picked = pick(&candidates, None, |name, index| {
            asked.push((name.to_owned(), index));
            name == "enp0s20f0u2"
        });
        assert_eq!(
            picked,
            Some(("enp0s20f0u2".into(), scoped("fe80::aa:bb", 16)))
        );
        assert_eq!(asked, [("wlan0".into(), 3), ("enp0s20f0u2".into(), 16)]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_a_quests_running_link_local_ethernet_address_is_picked() {
        let mut down = candidate("en15", 15, "fe80::1:2", 15);
        down.running = false;
        let candidates = [
            candidate("lo0", 1, "fe80::1", 1),
            candidate("utun3", 20, "fe80::3", 20),
            candidate("awdl0", 12, "fe80::4", 12),
            candidate("bridge0", 9, "fe80::5", 9),
            down,
            candidate("en16", 16, "2001:db8::7", 0),
            candidate("en0", 6, "fe80::6", 6),
            candidate("en16", 16, "fe80::aa:bb", 16),
        ];
        let mut asked = Vec::new();
        let picked = pick(&candidates, None, |name, index| {
            asked.push((name.to_owned(), index));
            name == "en16"
        });
        assert_eq!(picked, Some(("en16".into(), scoped("fe80::aa:bb", 16))));
        assert_eq!(asked, [("en0".into(), 6), ("en16".into(), 16)]);
    }

    #[test]
    fn a_scope_embedded_in_the_address_is_recovered() {
        let candidates = [candidate("en16", 16, "fe80:10::aa:bb", 0)];
        assert_eq!(
            pick(&candidates, None, |_, _| true),
            Some(("en16".into(), scoped("fe80::aa:bb", 16)))
        );
    }

    #[test]
    fn a_forced_interface_needs_no_quest() {
        let candidates = [
            candidate("en16", 16, "fe80::aa:bb", 16),
            candidate("lo0", 1, "fe80::1", 1),
        ];
        let picked = pick(&candidates, Some("lo0"), |_, _| {
            panic!("asked the registry")
        });
        assert_eq!(picked, Some(("lo0".into(), scoped("fe80::1", 1))));
        assert_eq!(pick(&candidates, Some("en9"), |_, _| true), None);
    }

    #[test]
    fn the_registry_is_asked_once_per_interface() {
        let mut interfaces = QuestInterfaces::new(None);
        let present = interfaces.present();
        let quest = [candidate("en16", 16, "fe80::aa:bb", 16)];
        let mut asked = 0;
        for _ in 0..3 {
            let found = interfaces.choose(&quest, |_| {
                asked += 1;
                true
            });
            assert_eq!(found, Some(scoped("fe80::aa:bb", 16)));
        }
        assert_eq!(asked, 1);
        assert!(present.load(Ordering::Acquire));
        let current = interfaces.current();
        assert_eq!(current.lock().unwrap().as_deref(), Some("en16"));

        assert_eq!(interfaces.choose(&[], |_| true), None);
        assert!(!present.load(Ordering::Acquire));
        assert_eq!(*current.lock().unwrap(), None);
        let replugged = [candidate("en16", 17, "fe80::aa:cc", 17)];
        interfaces.choose(&replugged, |_| {
            asked += 1;
            true
        });
        assert_eq!(asked, 2, "a new index is a new interface");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_forced_loopback_is_found_with_its_scope() {
        let mut interfaces = QuestInterfaces::new(Some("lo0".into()));
        // SAFETY: a NUL-terminated name.
        let lo0 = unsafe { libc::if_nametoindex(c"lo0".as_ptr()) };
        assert_eq!(
            interfaces.find(),
            Some(scoped("fe80::1", lo0)),
            "macOS gives lo0 fe80::1"
        );
    }
}
