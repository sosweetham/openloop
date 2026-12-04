//! Which way the client reaches the Mac, and the rules for asking for USB networking and moving
//! onto it, kept free of Android so they are tested on the Mac (docs/ARCHITECTURE.md
//! § Transports, § Wi-Fi).

use std::fmt;
use std::net::{Ipv6Addr, SocketAddrV6};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    /// `adb reverse` from the headset's own loopback.
    Adb,
    UsbNetwork,
    Wifi,
}

impl fmt::Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Route::Adb => "adb",
            Route::UsbNetwork => "USB networking",
            Route::Wifi => "Wi-Fi",
        })
    }
}

/// The route the link takes as the `debug.openloop.link` property sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkChoice {
    /// USB networking when it is up, else adb, else Wi-Fi.
    Auto,
    Adb,
    UsbNetwork,
    Wifi,
}

impl LinkChoice {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "" | "auto" => Some(Self::Auto),
            "adb" => Some(Self::Adb),
            "ncm" => Some(Self::UsbNetwork),
            "wifi" => Some(Self::Wifi),
            _ => None,
        }
    }

    pub fn allows(self, route: Route) -> bool {
        matches!(
            (self, route),
            (Self::Auto, _)
                | (Self::Adb, Route::Adb)
                | (Self::UsbNetwork, Route::UsbNetwork)
                | (Self::Wifi, Route::Wifi)
        )
    }
}

/// The app's place on screen, from OpenXR session states the main thread sees.
#[derive(Default)]
pub struct Foreground {
    focused: AtomicBool,
    /// Counts the times the session became ready: one per entry into the foreground.
    epoch: AtomicU32,
}

impl Foreground {
    pub fn ready(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub fn focus(&self, focused: bool) {
        self.focused.store(focused, Ordering::Release);
    }

    pub fn focused(&self) -> bool {
        self.focused.load(Ordering::Acquire)
    }

    pub fn epoch(&self) -> u32 {
        self.epoch.load(Ordering::Acquire)
    }
}

/// The route of the link up now, shared between threads.
#[derive(Default)]
pub struct Current(AtomicU8);

impl Current {
    pub fn set(&self, route: Option<Route>) {
        let code = match route {
            None => 0,
            Some(Route::Adb) => 1,
            Some(Route::UsbNetwork) => 2,
            Some(Route::Wifi) => 3,
        };
        self.0.store(code, Ordering::Release);
    }

    pub fn get(&self) -> Option<Route> {
        match self.0.load(Ordering::Acquire) {
            1 => Some(Route::Adb),
            2 => Some(Route::UsbNetwork),
            3 => Some(Route::Wifi),
            _ => None,
        }
    }
}

/// Holding a USB network request that has produced neither a network nor a link this long
/// may itself be what keeps the headset off the Mac, so it is given back.
pub const GIVE_UP: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Request,
    Release,
    /// Release the request and make it again, so its dialog shows again.
    Renew,
    Idle,
}

/// What the requester looks at each turn.
#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub focused: bool,
    pub epoch: u32,
    pub network_up: bool,
    /// A link to the Mac is up, either way.
    pub linked: bool,
    pub now: Instant,
}

/// When to ask Android for the USB network and when to give it back. The consent dialog shows
/// only while the app is in the foreground, so a request is made once per entry into it; focus
/// moving to the dialog and back does not ask again, so a refused dialog never loops. A refused
/// or dismissed dialog ends the request without telling the app, so a request that has brought
/// no network is made again on a later entry, once it is [`GIVE_UP`] old: a dialog that itself
/// restarts the session is then not asked twice.
pub struct Requester {
    choice: LinkChoice,
    held: Option<Held>,
    asked_in: Option<u32>,
}

#[derive(Clone, Copy)]
struct Held {
    at: Instant,
    network_seen: bool,
}

impl Requester {
    pub fn new(choice: LinkChoice) -> Self {
        Self {
            choice,
            held: None,
            asked_in: None,
        }
    }

    pub fn step(&mut self, seen: Seen) -> Action {
        if !self.choice.allows(Route::UsbNetwork) {
            return Action::Idle;
        }
        if let Some(held) = &mut self.held {
            held.network_seen |= seen.network_up;
            if held.network_seen || seen.now.saturating_duration_since(held.at) < GIVE_UP {
                return Action::Idle;
            }
            if !seen.linked {
                self.held = None;
                return Action::Release;
            }
            if seen.focused && self.asked_in != Some(seen.epoch) {
                self.asked_in = Some(seen.epoch);
                held.at = seen.now;
                return Action::Renew;
            }
            return Action::Idle;
        }
        if seen.focused && self.asked_in != Some(seen.epoch) {
            self.asked_in = Some(seen.epoch);
            self.held = Some(Held {
                at: seen.now,
                network_seen: false,
            });
            return Action::Request;
        }
        Action::Idle
    }

    /// The request could not be made; the next entry into the foreground tries again.
    pub fn failed(&mut self) {
        self.held = None;
    }
}

/// The Mac as found on one USB network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Peer {
    /// The Android network handle sockets bind to.
    pub handle: u64,
    pub mac: SocketAddrV6,
}

/// A USB-networking link that ends sooner than this after it started counts as short.
pub const STEADY: Duration = Duration::from_secs(10);
/// Short links in a row over one peer before it is left to adb.
pub const SHAKY_LINKS: u32 = 3;

/// USB-networking links that keep ending soon after they start mean a path that connects but
/// does not carry the stream, such as an MTU black hole or a firewall holding connections while
/// its prompt is unanswered. After [`SHAKY_LINKS`] of them in a row that peer is left to adb
/// until the network changes, since the headset would otherwise redial it forever.
#[derive(Default)]
pub struct Steadiness {
    peer: Option<Peer>,
    short: u32,
}

impl Steadiness {
    /// Records that a link over `peer` ended after `lasted`; true when that leaves it to adb.
    pub fn ended(&mut self, peer: Peer, lasted: Duration) -> bool {
        if self.peer != Some(peer) {
            self.peer = Some(peer);
            self.short = 0;
        }
        if lasted >= STEADY {
            self.short = 0;
            return false;
        }
        self.short += 1;
        self.short == SHAKY_LINKS
    }

    pub fn shaky(&self, peer: &Peer) -> bool {
        self.peer.as_ref() == Some(peer) && self.short >= SHAKY_LINKS
    }
}

const ECHO_REQUEST: u8 = 128;
const ECHO_REPLY: u8 = 129;
const PAYLOAD: &[u8; 8] = b"openloop";
pub const ECHO_LEN: usize = 8 + PAYLOAD.len();

/// An ICMPv6 echo request for a ping socket, which fills in the identifier and checksum.
pub fn echo_request(sequence: u16) -> [u8; ECHO_LEN] {
    let mut out = [0u8; ECHO_LEN];
    out[0] = ECHO_REQUEST;
    out[6..8].copy_from_slice(&sequence.to_be_bytes());
    out[8..].copy_from_slice(PAYLOAD);
    out
}

/// Whether `packet`, as a ping socket reads it, answers [`echo_request`]`(sequence)`.
pub fn is_echo_reply(packet: &[u8], sequence: u16) -> bool {
    packet.len() >= ECHO_LEN
        && packet[0] == ECHO_REPLY
        && packet[1] == 0
        && packet[6..8] == sequence.to_be_bytes()
        && packet[8..ECHO_LEN] == *PAYLOAD
}

/// Whether an echo reply from `source` came from the Mac: the link's only other node, so any
/// link-local address that is not the headset's own.
pub fn is_mac(source: Ipv6Addr, own: &[Ipv6Addr]) -> bool {
    let o = source.octets();
    o[0] == 0xfe && o[1] & 0xc0 == 0x80 && !own.contains(&source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(now: Instant) -> Seen {
        Seen {
            focused: true,
            epoch: 1,
            network_up: false,
            linked: false,
            now,
        }
    }

    #[test]
    fn an_echo_request_is_what_a_ping_socket_sends() {
        let packet = echo_request(0x1234);
        assert_eq!(packet[..8], [128, 0, 0, 0, 0, 0, 0x12, 0x34]);
        assert_eq!(&packet[8..], b"openloop");
    }

    #[test]
    fn only_the_reply_to_this_probe_counts() {
        let mut reply = echo_request(7);
        reply[0] = 129;
        reply[2..6].copy_from_slice(&[0xab, 0xcd, 0x00, 0x2a]);
        assert!(is_echo_reply(&reply, 7));
        assert!(!is_echo_reply(&reply, 8), "another sequence");
        assert!(!is_echo_reply(&echo_request(7), 7), "a request");
        assert!(!is_echo_reply(&reply[..ECHO_LEN - 1], 7), "short");
        let mut other = reply;
        other[8] = b'x';
        assert!(!is_echo_reply(&other, 7), "someone else's payload");
    }

    #[test]
    fn the_mac_is_the_link_local_address_that_is_not_ours() {
        let own: Ipv6Addr = "fe80::1c:2".parse().unwrap();
        assert!(is_mac("fe80::aa:bb".parse().unwrap(), &[own]));
        assert!(!is_mac(own, &[own]));
        assert!(!is_mac("2001:db8::1".parse().unwrap(), &[own]));
        assert!(!is_mac("::1".parse().unwrap(), &[own]));
    }

    #[test]
    fn focus_moving_to_the_dialog_and_back_does_not_ask_again() {
        let start = Instant::now();
        let mut requester = Requester::new(LinkChoice::Auto);
        assert_eq!(requester.step(seen(start)), Action::Request);
        for focused in [false, true, false, true] {
            let s = Seen {
                focused,
                linked: true,
                ..seen(start)
            };
            assert_eq!(requester.step(s), Action::Idle);
        }
    }

    #[test]
    fn a_refused_request_is_asked_again_only_on_the_next_entry() {
        let start = Instant::now();
        let mut requester = Requester::new(LinkChoice::Auto);
        assert_eq!(requester.step(seen(start)), Action::Request);
        let later = start + GIVE_UP;
        assert_eq!(requester.step(seen(later)), Action::Release);
        assert_eq!(requester.step(seen(later)), Action::Idle, "same entry");
        let back = Seen {
            epoch: 2,
            ..seen(later)
        };
        assert_eq!(requester.step(back), Action::Request);
    }

    #[test]
    fn a_request_is_held_while_a_link_or_the_network_is_up() {
        let start = Instant::now();
        let mut linked = Requester::new(LinkChoice::Auto);
        linked.step(seen(start));
        let s = Seen {
            linked: true,
            ..seen(start + 10 * GIVE_UP)
        };
        assert_eq!(linked.step(s), Action::Idle);

        let mut networked = Requester::new(LinkChoice::Auto);
        networked.step(seen(start));
        let up = Seen {
            network_up: true,
            ..seen(start)
        };
        networked.step(up);
        assert_eq!(
            networked.step(seen(start + 10 * GIVE_UP)),
            Action::Idle,
            "an unplugged network comes back to a held request"
        );
    }

    #[test]
    fn nothing_is_asked_unfocused_or_when_adb_is_chosen() {
        let now = Instant::now();
        let unfocused = Seen {
            focused: false,
            ..seen(now)
        };
        assert_eq!(
            Requester::new(LinkChoice::Auto).step(unfocused),
            Action::Idle
        );
        assert_eq!(
            Requester::new(LinkChoice::Adb).step(seen(now)),
            Action::Idle
        );
        assert_eq!(
            Requester::new(LinkChoice::Wifi).step(seen(now)),
            Action::Idle
        );
        assert_eq!(
            Requester::new(LinkChoice::UsbNetwork).step(seen(now)),
            Action::Request
        );
    }

    #[test]
    fn a_dialog_refused_while_adb_is_up_is_asked_again_on_a_later_entry() {
        let start = Instant::now();
        let mut requester = Requester::new(LinkChoice::Auto);
        assert_eq!(requester.step(seen(start)), Action::Request);
        let linked = |epoch, now| Seen {
            epoch,
            linked: true,
            ..seen(now)
        };
        assert_eq!(
            requester.step(linked(2, start + GIVE_UP / 2)),
            Action::Idle,
            "a dialog that restarts the session is not asked twice"
        );
        let later = start + GIVE_UP;
        assert_eq!(requester.step(linked(2, later)), Action::Renew);
        assert_eq!(
            requester.step(linked(2, later + GIVE_UP)),
            Action::Idle,
            "same entry"
        );
        let unfocused = Seen {
            focused: false,
            ..linked(3, later + GIVE_UP)
        };
        assert_eq!(requester.step(unfocused), Action::Idle);
        assert_eq!(requester.step(linked(3, later + GIVE_UP)), Action::Renew);
    }

    #[test]
    fn an_allowed_request_is_never_renewed() {
        let start = Instant::now();
        let mut requester = Requester::new(LinkChoice::Auto);
        requester.step(seen(start));
        let up = Seen {
            network_up: true,
            linked: true,
            ..seen(start)
        };
        requester.step(up);
        let back = Seen {
            epoch: 2,
            linked: true,
            ..seen(start + 10 * GIVE_UP)
        };
        assert_eq!(requester.step(back), Action::Idle);
    }

    #[test]
    fn a_failed_request_waits_for_the_next_entry() {
        let now = Instant::now();
        let mut requester = Requester::new(LinkChoice::Auto);
        assert_eq!(requester.step(seen(now)), Action::Request);
        requester.failed();
        assert_eq!(
            requester.step(seen(now + GIVE_UP)),
            Action::Idle,
            "nothing to release"
        );
        assert_eq!(requester.step(seen(now)), Action::Idle);
        let back = Seen {
            epoch: 2,
            ..seen(now)
        };
        assert_eq!(requester.step(back), Action::Request);
    }

    #[test]
    fn links_that_keep_dying_leave_the_peer_to_adb() {
        let peer = Peer {
            handle: 42,
            mac: "[fe80::aa:bb%5]:47800".parse().unwrap(),
        };
        let short = STEADY / 4;
        let mut steadiness = Steadiness::default();
        assert!(!steadiness.ended(peer, short));
        assert!(
            !steadiness.ended(peer, STEADY),
            "a steady link starts the count again"
        );
        for _ in 1..SHAKY_LINKS {
            assert!(!steadiness.ended(peer, short));
            assert!(!steadiness.shaky(&peer));
        }
        assert!(steadiness.ended(peer, short), "said once");
        assert!(steadiness.shaky(&peer));
        let replugged = Peer { handle: 43, ..peer };
        assert!(!steadiness.shaky(&replugged), "a new network starts afresh");
        assert!(!steadiness.ended(replugged, short));
        assert!(!steadiness.shaky(&peer));
    }

    #[test]
    fn the_property_names_a_choice() {
        assert_eq!(LinkChoice::parse(""), Some(LinkChoice::Auto));
        assert_eq!(LinkChoice::parse("auto"), Some(LinkChoice::Auto));
        assert_eq!(LinkChoice::parse("adb"), Some(LinkChoice::Adb));
        assert_eq!(LinkChoice::parse("ncm"), Some(LinkChoice::UsbNetwork));
        assert_eq!(LinkChoice::parse("wifi"), Some(LinkChoice::Wifi));
        assert_eq!(LinkChoice::parse("bluetooth"), None);
        assert!(!LinkChoice::Adb.allows(Route::UsbNetwork));
        assert!(!LinkChoice::Adb.allows(Route::Wifi));
        assert!(!LinkChoice::UsbNetwork.allows(Route::Adb));
        assert!(!LinkChoice::Wifi.allows(Route::UsbNetwork));
        assert!(LinkChoice::Wifi.allows(Route::Wifi));
        let routes = [Route::Adb, Route::UsbNetwork, Route::Wifi];
        assert!(routes.iter().all(|&r| LinkChoice::Auto.allows(r)));
    }

    #[test]
    fn the_current_route_round_trips() {
        let current = Current::default();
        assert_eq!(current.get(), None);
        for route in [
            Some(Route::Adb),
            Some(Route::UsbNetwork),
            Some(Route::Wifi),
            None,
        ] {
            current.set(route);
            assert_eq!(current.get(), route);
        }
    }
}
