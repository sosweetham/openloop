//! Wi-Fi in `openloopd`: its iroh node, the headsets paired with it, and the two ways a headset
//! is paired: over USB as it links up, and from the control API (`openloopd wifi pair`). Only a
//! paired headset gets a link; any other is refused before it can send a message
//! (docs/ARCHITECTURE.md § Wi-Fi).

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use openloop_control::{WifiHeadset, WifiStatus};
use openloop_protocol::{Message, WifiHost};
use openloop_stream::link::{SILENCE_TIMEOUT, StreamLink, WRITE_TIMEOUT};
use openloop_stream::{Headset, Link, Reply, Route, Transport};
use openloop_wifi::{Allow, Closer, Duplex, Key, Node, Options};

use crate::log;

/// `openloopd wifi pair` with no key pairs the one headset refused this recently.
const RECENT: Duration = Duration::from_secs(600);
/// With none refused that recently, the next headset to connect within this is paired.
const WINDOW: Duration = Duration::from_secs(120);
const MAX_REFUSED: usize = 8;

pub struct Wifi {
    node: Node,
    /// The UDP port asked for, 0 for any.
    asked_port: u16,
    /// Whether it listens beyond loopback, as only the instance on USB port 47800 does.
    lan: bool,
    pairing: Arc<Pairing>,
    /// What headsets show this computer as.
    name: String,
    headset: Weak<Headset>,
    /// The links up now, to cut a headset off as it is unpaired. Forgetting a key and taking a
    /// link in both hold this lock, so a link the node let in just before its key was forgotten
    /// is refused rather than kept.
    links: Mutex<Vec<(Key, Closer)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Wifi {
    /// Starts the node on UDP `port`, or any free port if it is taken, and hands the paired
    /// headsets' links to `headset`. With `lan` it listens on every interface and announces
    /// itself over mDNS; without, it listens on loopback alone, as a test instance does.
    pub fn start(headset: &Arc<Headset>, port: u16, lan: bool) -> io::Result<Arc<Wifi>> {
        let dir = openloop_control::wifi_state_dir();
        let secret = openloop_wifi::secret_in(&dir.join("wifi-key"))?;
        let name = host_name();
        let pairing = Arc::new(Pairing::load(dir.join("wifi.json")));
        let allow: Allow = {
            let pairing = pairing.clone();
            Arc::new(move |key| pairing.allows(key))
        };
        let node = Node::start(Options {
            secret,
            port: Some(port),
            allow: Some(allow),
            advertise: lan.then(|| name.clone()),
            discover: false,
            loopback: !lan,
        })?;
        Ok(Arc::new(Wifi {
            node,
            asked_port: port,
            lan,
            pairing,
            name,
            headset: Arc::downgrade(headset),
            links: Mutex::default(),
        }))
    }

    /// Serves the paired headsets to the headset this was started for.
    pub fn serve(self: &Arc<Self>) {
        log!(
            "Wi-Fi on UDP port {} as {} ({} paired)",
            self.node.port(),
            self.node.key(),
            self.pairing.count()
        );
        let warning = self.warning();
        if !warning.is_empty() {
            log!("Wi-Fi: {warning}");
        }
        if let Some(headset) = self.headset.upgrade() {
            headset.accept(Box::new(Accept(self.clone())));
        }
    }

    /// A headset's `PairWifi` over `route`: over USB its key is paired; over any route it is
    /// told, on the link it asked over, how to reach this computer.
    pub fn asked(self: &Arc<Self>, key: [u8; 32], route: Route, reply: Reply) {
        let wifi = self.clone();
        // Pairing saves a file, which the link thread the request came on must not wait for.
        let spawned = thread::Builder::new()
            .name("openloopd-pair".into())
            .spawn(move || {
                let Some(headset) = wifi.headset.upgrade() else {
                    return;
                };
                if route != Route::Wifi {
                    let name = headset
                        .state()
                        .profile
                        .as_ref()
                        .map(|p| p.name.clone())
                        .unwrap_or_default();
                    wifi.pairing.pair(Key(key), &name, &format!("over {route}"));
                }
                reply.send(&Message::WifiHost(wifi.host()));
            });
        if let Err(e) = spawned {
            log!("Wi-Fi: cannot pair a headset: {e}");
        }
    }

    fn host(&self) -> WifiHost {
        WifiHost {
            key: self.node.key().0,
            name: self.name.clone(),
            addresses: self
                .node
                .addresses()
                .iter()
                .map(ToString::to_string)
                .collect(),
        }
    }

    pub fn status(&self) -> WifiStatus {
        self.pairing.status(WifiStatus {
            on: true,
            key: self.node.key().to_string(),
            port: self.node.port(),
            addresses: self.host().addresses,
            ..WifiStatus::default()
        })
    }

    /// Why headsets may not reach this computer, if anything here can tell; empty otherwise.
    pub fn warning(&self) -> String {
        if !self.lan {
            return "only this computer can reach it: any instance but the one on USB port \
                    47800 listens on loopback alone"
                .to_owned();
        }
        let port = self.node.port();
        if self.asked_port != 0 && port != self.asked_port {
            return format!(
                "UDP port {} is taken, so headsets reach this computer on {port}, which a \
                 firewall that lets {} in still keeps out",
                self.asked_port, self.asked_port
            );
        }
        if firewall::blocks(port) {
            return format!(
                "the firewall (ufw) keeps headsets out: `sudo ufw allow {port}/udp` lets them in"
            );
        }
        String::new()
    }

    /// `Request::WifiPair`: what it did, for the person who asked.
    pub fn pair(&self, key: Option<&str>) -> Result<String, String> {
        self.pairing.pair_asked(key)
    }

    /// `Request::WifiForget`; a link the headset has up is cut.
    pub fn forget(&self, key: &str) -> Result<String, String> {
        let links = lock(&self.links);
        let (gone, message) = self.pairing.forget(key)?;
        for (_, closer) in links.iter().filter(|(k, _)| *k == gone) {
            closer.refuse();
        }
        Ok(message)
    }

    /// Takes the link `key` came in on, unless its key was forgotten since the node let it in:
    /// that one is refused, and `false`.
    fn linked(&self, key: Key, closer: Closer) -> bool {
        let mut links = lock(&self.links);
        links.retain(|(_, c)| !c.closed());
        if !self.pairing.is_paired(key) {
            closer.refuse();
            return false;
        }
        links.push((key, closer));
        true
    }
}

/// The paired headsets' links, as the node lets them in.
struct Accept(Arc<Wifi>);

impl Transport for Accept {
    fn accept(&mut self) -> io::Result<Box<dyn Link>> {
        loop {
            let Duplex {
                key,
                mut reader,
                mut writer,
                closer,
            } = self.0.node.accept()?;
            if !self.0.linked(key, closer.clone()) {
                log!(
                    "Wi-Fi: headset {} was unpaired as it linked up; cut off",
                    key.short()
                );
                continue;
            }
            reader.set_timeout(Some(SILENCE_TIMEOUT));
            writer.set_timeout(Some(WRITE_TIMEOUT));
            log!("Wi-Fi: headset {} linked up", key.short());
            return Ok(Box::new(StreamLink::over(
                Box::new(reader),
                Box::new(writer),
                Box::new(move || closer.close()),
            )));
        }
    }

    fn route(&self) -> Route {
        Route::Wifi
    }
}

/// The headsets paired with this computer, kept in `path`, and those refused lately.
struct Pairing {
    path: PathBuf,
    state: Mutex<PairingState>,
}

#[derive(Default)]
struct PairingState {
    paired: Vec<Paired>,
    /// The latest first.
    refused: VecDeque<Refused>,
    /// Until when the next headset to connect is paired.
    window: Option<Instant>,
}

#[derive(Clone)]
struct Paired {
    key: Key,
    name: String,
    at_ms: u64,
}

struct Refused {
    key: Key,
    at_ms: u64,
    at: Instant,
}

impl Pairing {
    fn load(path: PathBuf) -> Pairing {
        let paired = match fs::read(&path) {
            Ok(bytes) => parse(&bytes).unwrap_or_else(|e| {
                log!(
                    "Wi-Fi: cannot read the paired headsets in {} ({e}); none is paired until \
                     one is paired again",
                    path.display()
                );
                Vec::new()
            }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                log!("Wi-Fi: cannot read {} ({e})", path.display());
                Vec::new()
            }
        };
        Pairing {
            path,
            state: Mutex::new(PairingState {
                paired,
                ..PairingState::default()
            }),
        }
    }

    fn count(&self) -> usize {
        lock(&self.state).paired.len()
    }

    fn is_paired(&self, key: Key) -> bool {
        lock(&self.state).paired.iter().any(|p| p.key == key)
    }

    /// Whether `key` may link up; a key that may not is remembered for `openloopd wifi pair`.
    fn allows(&self, key: Key) -> bool {
        let mut state = lock(&self.state);
        if state.paired.iter().any(|p| p.key == key) {
            return true;
        }
        let now = Instant::now();
        if let Some(until) = state.window.take()
            && now < until
        {
            self.add(&mut state, key, "", "while pairing was open");
            return true;
        }
        let told = state
            .refused
            .iter()
            .any(|r| r.key == key && now - r.at < RECENT);
        state.refused.retain(|r| r.key != key);
        state.refused.push_front(Refused {
            key,
            at_ms: log::unix_ms(),
            at: now,
        });
        state.refused.truncate(MAX_REFUSED);
        if !told {
            log!(
                "Wi-Fi: refused headset {}, which is not paired with this computer; \
                 `openloopd wifi pair` pairs it",
                key.short()
            );
        }
        false
    }

    fn pair(&self, key: Key, name: &str, how: &str) {
        let mut state = lock(&self.state);
        self.add(&mut state, key, name, how);
    }

    /// Pairs `key`, or renames it if it is paired, and saves the list; it is saved under the
    /// lock so that two changes cannot be saved out of order.
    fn add(&self, state: &mut PairingState, key: Key, name: &str, how: &str) {
        state.refused.retain(|r| r.key != key);
        match state.paired.iter_mut().find(|p| p.key == key) {
            Some(paired) if name.is_empty() || paired.name == name => return,
            Some(paired) => paired.name = name.to_owned(),
            None => {
                state.paired.push(Paired {
                    key,
                    name: name.to_owned(),
                    at_ms: log::unix_ms(),
                });
                log!(
                    "Wi-Fi: paired headset {}{} {how}",
                    key.short(),
                    if name.is_empty() {
                        String::new()
                    } else {
                        format!(" ({name})")
                    }
                );
            }
        }
        if let Err(e) = save(&self.path, &state.paired) {
            log!(
                "Wi-Fi: cannot save the paired headsets in {} ({e}); this pairing lasts until \
                 openloopd restarts",
                self.path.display()
            );
        }
    }

    fn pair_asked(&self, text: Option<&str>) -> Result<String, String> {
        let mut state = lock(&self.state);
        let now = Instant::now();
        let key = match text.map(str::trim).filter(|t| !t.is_empty()) {
            Some(text) => match text.parse::<Key>() {
                Ok(key) => key,
                Err(_) => {
                    let refused: Vec<Key> = state.refused.iter().map(|r| r.key).collect();
                    one_of(&refused, text, "refused lately")?
                }
            },
            None => {
                let recent: Vec<Key> = state
                    .refused
                    .iter()
                    .filter(|r| now - r.at < RECENT)
                    .map(|r| r.key)
                    .collect();
                match recent[..] {
                    [key] => key,
                    [] => {
                        state.window = Some(now + WINDOW);
                        return Ok(format!(
                            "The next headset to connect over Wi-Fi in the next {} s is paired: \
                             open OpenLoop in it now.",
                            WINDOW.as_secs()
                        ));
                    }
                    _ => {
                        let keys: Vec<String> = recent.iter().map(Key::short).collect();
                        return Err(format!(
                            "{} headsets were refused lately ({}); pair one by the start of its \
                             key, as `openloopd wifi` lists them",
                            recent.len(),
                            keys.join(", ")
                        ));
                    }
                }
            }
        };
        if state.paired.iter().any(|p| p.key == key) {
            return Ok(format!("Headset {} is already paired.", key.short()));
        }
        self.add(&mut state, key, "", "as asked");
        Ok(format!(
            "Paired headset {}. It connects over Wi-Fi at its next try, within a few seconds.",
            key.short()
        ))
    }

    /// Unpairs the one key `text` starts and saves the list. The list is saved first: when it
    /// cannot be, the key stays paired and nothing changes.
    fn forget(&self, text: &str) -> Result<(Key, String), String> {
        let mut state = lock(&self.state);
        let paired: Vec<Key> = state.paired.iter().map(|p| p.key).collect();
        let key = one_of(&paired, text, "paired")?;
        let kept: Vec<Paired> = state
            .paired
            .iter()
            .filter(|p| p.key != key)
            .cloned()
            .collect();
        save(&self.path, &kept).map_err(|e| {
            format!(
                "cannot save {} ({e}); headset {} is still paired",
                self.path.display(),
                key.short()
            )
        })?;
        state.paired = kept;
        log!("Wi-Fi: unpaired headset {}", key.short());
        Ok((
            key,
            format!(
                "Unpaired headset {}: it can no longer connect over Wi-Fi.",
                key.short()
            ),
        ))
    }

    fn status(&self, base: WifiStatus) -> WifiStatus {
        let state = lock(&self.state);
        let now = Instant::now();
        WifiStatus {
            paired: state
                .paired
                .iter()
                .map(|p| WifiHeadset {
                    key: p.key.to_string(),
                    name: p.name.clone(),
                    at_ms: p.at_ms,
                })
                .collect(),
            refused: state
                .refused
                .iter()
                .filter(|r| now - r.at < RECENT)
                .map(|r| WifiHeadset {
                    key: r.key.to_string(),
                    name: String::new(),
                    at_ms: r.at_ms,
                })
                .collect(),
            pairing_until_ms: state
                .window
                .filter(|until| now < *until)
                .map(|until| log::unix_ms() + (until - now).as_millis() as u64),
            ..base
        }
    }
}

/// The one key in `keys` that `text` starts, as hex.
fn one_of(keys: &[Key], text: &str, which: &str) -> Result<Key, String> {
    let text = text.trim().to_ascii_lowercase();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "{text:?} is not a key, nor the start of one: keys are hex"
        ));
    }
    let matching: Vec<Key> = keys
        .iter()
        .copied()
        .filter(|k| k.to_string().starts_with(&text))
        .collect();
    match matching[..] {
        [key] => Ok(key),
        [] => Err(format!(
            "no headset {which} has a key starting {text}; `openloopd wifi` lists them"
        )),
        _ => Err(format!(
            "more than one headset {which} has a key starting {text}; give more of it"
        )),
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<Paired>, String> {
    let file: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let headsets: Vec<WifiHeadset> =
        serde_json::from_value(file.get("headsets").cloned().unwrap_or_default())
            .map_err(|e| e.to_string())?;
    headsets
        .into_iter()
        .map(|h| {
            Ok(Paired {
                key: h.key.parse()?,
                name: h.name,
                at_ms: h.at_ms,
            })
        })
        .collect()
}

fn save(path: &std::path::Path, paired: &[Paired]) -> io::Result<()> {
    let headsets: Vec<WifiHeadset> = paired
        .iter()
        .map(|p| WifiHeadset {
            key: p.key.to_string(),
            name: p.name.clone(),
            at_ms: p.at_ms,
        })
        .collect();
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({ "headsets": headsets }))
        .map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("json.partial");
    fs::write(&partial, bytes)?;
    fs::rename(partial, path)
}

/// The host's firewall, as far as a user may read its settings.
mod firewall {
    /// Whether ufw is on and keeps UDP `port` out. Other firewalls are not looked at.
    #[cfg(target_os = "linux")]
    pub fn blocks(port: u16) -> bool {
        let read = |path| std::fs::read_to_string(path).unwrap_or_default();
        let enabled = read("/etc/ufw/ufw.conf")
            .lines()
            .any(|line| line.trim() == "ENABLED=yes");
        let accepts = read("/etc/default/ufw")
            .lines()
            .any(|line| line.trim() == "DEFAULT_INPUT_POLICY=\"ACCEPT\"");
        enabled && !accepts && !allowed(&read("/etc/ufw/user.rules"), port)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn blocks(_port: u16) -> bool {
        false
    }

    /// Whether ufw's rules, as `ufw` saves them, let UDP `port` in: each rule is a line
    /// `### tuple ### ACTION PROTO DPORT DST SPORT SRC [APPS] DIRECTION`.
    #[cfg(any(target_os = "linux", test))]
    pub fn allowed(rules: &str, port: u16) -> bool {
        rules
            .lines()
            .filter_map(|line| line.strip_prefix("### tuple ### "))
            .map(|tuple| tuple.split_whitespace().collect::<Vec<_>>())
            .any(|fields| {
                matches!(fields.first(), Some(&("allow" | "limit")))
                    && matches!(fields.get(1), Some(&("udp" | "any")))
                    && fields.get(2).is_some_and(|ports| covers(ports, port))
                    && fields.last() == Some(&"in")
            })
    }

    /// `any`, or ports and ranges `LOW:HIGH` separated by commas.
    #[cfg(any(target_os = "linux", test))]
    fn covers(ports: &str, port: u16) -> bool {
        ports == "any"
            || ports.split(',').any(|part| match part.split_once(':') {
                Some((low, high)) => {
                    low.parse::<u16>().is_ok_and(|low| low <= port)
                        && high.parse::<u16>().is_ok_and(|high| port <= high)
                }
                None => part.parse() == Ok(port),
            })
    }
}

/// What headsets show this computer as: its host name without `.local`.
fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: a writable buffer of the length given.
    let named = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0;
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let name = String::from_utf8_lossy(&buf[..end]);
    match name.trim_end_matches(".local") {
        name if named && !name.is_empty() => name.to_owned(),
        _ => "OpenLoop".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> Key {
        Key([byte; 32])
    }

    fn pairing(name: &str) -> (Pairing, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("openloopd-wifi-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (Pairing::load(dir.join("wifi.json")), dir)
    }

    #[test]
    fn a_paired_headset_is_let_in_and_stays_paired_across_restarts() {
        let (pairing, dir) = pairing("kept");
        assert!(!pairing.allows(key(1)));
        pairing.pair(key(1), "Quest 3", "over adb");
        assert!(pairing.allows(key(1)));
        assert!(!pairing.allows(key(2)));
        let again = Pairing::load(dir.join("wifi.json"));
        assert!(again.allows(key(1)));
        assert_eq!(
            again.status(WifiStatus::default()).paired[0].name,
            "Quest 3"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pairing_with_no_key_takes_the_one_headset_refused_lately_else_opens_a_window() {
        let (pairing, dir) = pairing("asked");
        let opened = pairing.pair_asked(None).unwrap();
        assert!(opened.contains("next headset"), "{opened}");
        assert!(pairing.allows(key(3)), "the window lets the next one in");
        assert!(!pairing.allows(key(4)), "and only one");
        assert!(
            pairing
                .pair_asked(None)
                .unwrap()
                .contains("Paired headset 04040404")
        );
        assert!(pairing.allows(key(4)));
        assert!(!pairing.allows(key(5)));
        assert!(!pairing.allows(key(6)));
        let two = pairing.pair_asked(None).unwrap_err();
        assert!(two.contains("2 headsets"), "{two}");
        pairing.pair_asked(Some("0505")).unwrap();
        assert!(pairing.allows(key(5)));
        assert!(pairing.pair_asked(Some("zz")).is_err());
        assert!(pairing.pair_asked(Some("07")).is_err(), "never refused");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn forgetting_takes_a_key_or_its_start() {
        let (pairing, dir) = pairing("forget");
        pairing.pair(key(0x11), "", "over adb");
        pairing.pair(key(0x12), "", "over adb");
        assert!(pairing.forget("1").is_err(), "both start with 1");
        let (gone, _) = pairing.forget("1111").unwrap();
        assert_eq!(gone, key(0x11));
        assert!(!pairing.allows(key(0x11)));
        assert!(pairing.allows(key(0x12)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_forget_that_cannot_be_saved_leaves_the_key_paired() {
        let (pairing, dir) = pairing("unsaved");
        pairing.pair(key(0x21), "", "over adb");
        // A directory where the list's temporary file goes makes the save fail.
        fs::create_dir_all(dir.join("wifi.json.partial")).unwrap();
        let error = pairing.forget("2121").unwrap_err();
        assert!(error.contains("still paired"), "{error}");
        assert!(pairing.is_paired(key(0x21)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_ufw_rule_lets_the_port_in_by_number_range_or_any() {
        let rules = "### tuple ### allow udp 1714:1764 0.0.0.0/0 any 0.0.0.0/0 KDE%20Connect - in\n\
                     ### tuple ### allow tcp 47801 0.0.0.0/0 any 0.0.0.0/0 in\n\
                     ### tuple ### deny udp 9000 0.0.0.0/0 any 0.0.0.0/0 in\n";
        assert!(firewall::allowed(rules, 1714) && firewall::allowed(rules, 1764));
        assert!(!firewall::allowed(rules, 47801), "a TCP rule");
        assert!(!firewall::allowed(rules, 9000), "a deny rule");
        let lan = "### tuple ### allow udp 80,47801 0.0.0.0/0 any 192.168.1.0/24 in\n";
        assert!(firewall::allowed(lan, 47801));
        let all = "### tuple ### allow any any 0.0.0.0/0 any 192.168.1.0/24 in\n";
        assert!(firewall::allowed(all, 47801));
        assert!(!firewall::allowed("", 47801));
    }

    #[test]
    fn a_corrupt_list_pairs_nobody() {
        let (_, dir) = pairing("corrupt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("wifi.json"), b"{ not json").unwrap();
        assert!(!Pairing::load(dir.join("wifi.json")).allows(key(1)));
        fs::remove_dir_all(dir).unwrap();
    }
}
