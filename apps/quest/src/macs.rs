//! The Macs the headset reaches over Wi-Fi: each Mac that told it how over USB, kept in a file
//! between runs, and the order it dials them in. Free of Android, so its tests run on the Mac
//! (docs/ARCHITECTURE.md § Wi-Fi).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// A Mac that did not link up is not dialled again for this long. Short, because a Mac that
/// refused the headset pairs it with `openloopd wifi pair` and then expects it at once.
pub const WAIT: Duration = Duration::from_secs(5);
/// The most Macs kept; the one heard from longest ago goes first.
const MAX_KEPT: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mac {
    pub key: [u8; 32],
    pub name: String,
    pub addresses: Vec<SocketAddr>,
}

impl Mac {
    /// What the wearer is shown it as.
    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            "the computer"
        } else {
            &self.name
        }
    }
}

#[derive(Default)]
pub struct Macs {
    /// The latest heard from first.
    known: Vec<Mac>,
    /// Until when a Mac is not dialled.
    waiting: HashMap<[u8; 32], Instant>,
}

impl Macs {
    /// The list as [`Macs::text`] writes it; lines it cannot read are left out.
    pub fn parse(text: &str) -> Self {
        let known = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, '\t');
                let key = hex_key(fields.next()?)?;
                let addresses = fields
                    .next()?
                    .split(',')
                    .filter_map(|a| a.parse().ok())
                    .collect();
                let name = fields.next().unwrap_or_default().to_owned();
                Some(Mac {
                    key,
                    name,
                    addresses,
                })
            })
            .take(MAX_KEPT)
            .collect();
        Self {
            known,
            waiting: HashMap::new(),
        }
    }

    /// One line a Mac: its key in hex, its addresses and its name, separated by tabs.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for mac in &self.known {
            mac.key.iter().for_each(|b| {
                let _ = write!(out, "{b:02x}");
            });
            let addresses: Vec<String> = mac.addresses.iter().map(ToString::to_string).collect();
            let name: String = mac
                .name
                .chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect();
            let _ = writeln!(out, "\t{}\t{name}", addresses.join(","));
        }
        out
    }

    /// A Mac told the headset how to reach it; true when that changes the list.
    pub fn learned(&mut self, mac: Mac) -> bool {
        let was = self.known.iter().position(|m| m.key == mac.key);
        if was == Some(0) && self.known[0] == mac {
            return false;
        }
        if let Some(i) = was {
            self.known.remove(i);
        }
        self.known.insert(0, mac);
        self.known.truncate(MAX_KEPT);
        true
    }

    pub fn knows(&self, key: &[u8; 32]) -> bool {
        self.known.iter().any(|m| &m.key == key)
    }

    /// The next Mac to dial: of those the headset knows, first those advertising now, at every
    /// address either way gives; then the others it knows; then the ones advertising that it
    /// does not know, which refuse it but list it to be paired. None that failed in the last
    /// [`WAIT`].
    pub fn next(&self, advertising: &[Mac], now: Instant) -> Option<Mac> {
        let ready = |key: &[u8; 32]| self.waiting.get(key).is_none_or(|until| now >= *until);
        let seen = |key: &[u8; 32]| advertising.iter().find(|m| &m.key == key);
        let known_seen = self.known.iter().filter_map(|mac| {
            let seen = seen(&mac.key)?;
            let mut addresses = seen.addresses.clone();
            addresses.extend(mac.addresses.iter().filter(|a| !seen.addresses.contains(a)));
            let name = if seen.name.is_empty() {
                mac.name.clone()
            } else {
                seen.name.clone()
            };
            Some(Mac {
                key: mac.key,
                name,
                addresses,
            })
        });
        let known_unseen = self
            .known
            .iter()
            .filter(|mac| seen(&mac.key).is_none() && !mac.addresses.is_empty())
            .cloned();
        let unknown = advertising.iter().filter(|m| !self.knows(&m.key)).cloned();
        known_seen
            .chain(known_unseen)
            .chain(unknown)
            .find(|mac| ready(&mac.key))
    }

    /// Dialling `key` failed, or its link ended before it carried anything.
    pub fn failed(&mut self, key: [u8; 32], now: Instant) {
        self.waiting.retain(|_, until| now < *until);
        self.waiting.insert(key, now + WAIT);
    }

    pub fn linked(&mut self, key: &[u8; 32]) {
        self.waiting.remove(key);
    }
}

fn hex_key(text: &str) -> Option<[u8; 32]> {
    let text = text.as_bytes();
    if text.len() != 64 {
        return None;
    }
    let mut key = [0u8; 32];
    for (byte, pair) in key.iter_mut().zip(text.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac(byte: u8, name: &str, addresses: &[&str]) -> Mac {
        Mac {
            key: [byte; 32],
            name: name.into(),
            addresses: addresses.iter().map(|a| a.parse().unwrap()).collect(),
        }
    }

    #[test]
    fn the_list_reads_back_what_it_wrote() {
        let mut macs = Macs::default();
        assert!(macs.learned(mac(
            1,
            "studio",
            &["192.168.1.24:47801", "[2001:db8::5]:47801"]
        )));
        assert!(macs.learned(mac(2, "", &[])));
        assert!(macs.learned(mac(3, "tab\there", &["10.0.0.2:47801"])));
        let again = Macs::parse(&macs.text());
        assert_eq!(again.known.len(), 3);
        assert_eq!(again.known[0].name, "tab here");
        assert_eq!(again.known[1], mac(2, "", &[]));
        assert_eq!(again.known[2], macs.known[2]);
        let damaged = format!(
            "nonsense\n{}\n\tx\tno key\n",
            macs.text().lines().next().unwrap()
        );
        assert_eq!(Macs::parse(&damaged).known.len(), 1);
    }

    #[test]
    fn learning_a_mac_again_moves_it_first_and_changes_it_only_when_it_moved() {
        let mut macs = Macs::default();
        macs.learned(mac(1, "a", &["10.0.0.1:47801"]));
        macs.learned(mac(2, "b", &["10.0.0.2:47801"]));
        assert!(
            !macs.learned(mac(2, "b", &["10.0.0.2:47801"])),
            "nothing new"
        );
        assert!(macs.learned(mac(1, "a", &["10.0.0.9:47801"])));
        assert_eq!(macs.known[0], mac(1, "a", &["10.0.0.9:47801"]));
        assert_eq!(macs.known.len(), 2);
        for byte in 10..40 {
            macs.learned(mac(byte, "", &[]));
        }
        assert_eq!(macs.known.len(), MAX_KEPT);
        assert!(!macs.knows(&[1; 32]), "the oldest is dropped");
    }

    #[test]
    fn a_known_mac_advertising_now_comes_first_at_every_address() {
        let now = Instant::now();
        let mut macs = Macs::default();
        macs.learned(mac(1, "old", &["10.0.0.1:47801"]));
        macs.learned(mac(2, "desk", &["10.0.0.2:47801"]));
        let advertising = [
            mac(9, "stranger", &["10.0.0.9:47801"]),
            mac(1, "", &["10.0.0.11:47801"]),
        ];
        let first = macs.next(&advertising, now).unwrap();
        assert_eq!(first.key, [1; 32]);
        assert_eq!(first.name, "old", "its kept name when it advertises none");
        assert_eq!(
            first.addresses,
            mac(0, "", &["10.0.0.11:47801", "10.0.0.1:47801"]).addresses
        );
        macs.failed([1; 32], now);
        assert_eq!(macs.next(&advertising, now).unwrap().key, [2; 32]);
        macs.failed([2; 32], now);
        let last = macs.next(&advertising, now).unwrap();
        assert_eq!(last.key, [9; 32], "a stranger, to be listed for pairing");
        macs.failed([9; 32], now);
        assert_eq!(macs.next(&advertising, now), None);
        assert_eq!(macs.next(&advertising, now + WAIT).unwrap().key, [1; 32]);
        macs.linked(&[9; 32]);
        assert_eq!(macs.next(&advertising, now).unwrap().key, [9; 32]);
    }

    #[test]
    fn a_known_mac_without_addresses_waits_until_it_advertises() {
        let now = Instant::now();
        let mut macs = Macs::default();
        macs.learned(mac(1, "", &[]));
        assert_eq!(macs.next(&[], now), None);
        let advertising = [mac(1, "laptop", &["10.0.0.1:47801"])];
        assert_eq!(macs.next(&advertising, now).unwrap().name, "laptop");
        assert_eq!(mac(1, "", &[]).label(), "the computer");
    }
}
