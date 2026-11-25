//! The Mac's app library as the headset sees it: the network thread folds `Library`, `AppIcon`
//! and `AppNotice` into a [`Shelf`] and hands the render thread immutable [`Library`]
//! snapshots; the menu's launch and stop requests go back through a one-slot [`Requests`]
//! mailbox the network thread drains (docs/ARCHITECTURE.md § App library).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use openloop_protocol::{LibraryApp, MAX_ICON_SIZE, Message};

/// Straight-alpha RGBA8, rows top first.
#[derive(Debug, PartialEq)]
pub struct Icon {
    pub size: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: u32,
    pub name: String,
    pub running: bool,
    pub in_front: bool,
    pub icon: Option<Arc<Icon>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    /// Counts up across links, so a repeated text is still a new notice.
    pub seq: u64,
    pub id: u32,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub apps: Vec<App>,
    pub notice: Option<Notice>,
    /// Changes with every snapshot, so the menu redraws on it alone.
    pub revision: u64,
}

impl Library {
    pub fn app(&self, id: u32) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }
}

/// The network thread's library for the current link.
#[derive(Default)]
pub struct Shelf {
    library: Library,
    /// Icons by app id; an icon may arrive for an app the next list names.
    icons: Vec<(u32, Arc<Icon>)>,
    notices: u64,
}

impl Shelf {
    /// Folds in `message`; `true` when the library changed and a snapshot is due. Other
    /// messages are left alone.
    pub fn apply(&mut self, message: &Message) -> bool {
        match message {
            Message::Library(apps) => {
                self.icons
                    .retain(|(id, _)| apps.iter().any(|a| a.id == *id));
                self.library.apps = apps.iter().map(|a| self.app(a)).collect();
            }
            Message::AppIcon { id, size, rgba } => {
                let side = usize::from(*size);
                if *size == 0 || *size > MAX_ICON_SIZE || rgba.len() != side * side * 4 {
                    return false;
                }
                let icon = Arc::new(Icon {
                    size: side,
                    rgba: rgba.clone(),
                });
                self.icons.retain(|(i, _)| i != id);
                self.icons.push((*id, icon.clone()));
                if let Some(app) = self.library.apps.iter_mut().find(|a| a.id == *id) {
                    app.icon = Some(icon);
                }
            }
            Message::AppNotice { id, text } => {
                self.notices += 1;
                self.library.notice = Some(Notice {
                    seq: self.notices,
                    id: *id,
                    text: text.clone(),
                });
            }
            _ => return false,
        }
        self.library.revision += 1;
        true
    }

    fn app(&self, app: &LibraryApp) -> App {
        App {
            id: app.id,
            name: app.name.clone(),
            running: app.running,
            in_front: app.in_front,
            icon: self
                .icons
                .iter()
                .find(|(id, _)| *id == app.id)
                .map(|(_, icon)| icon.clone()),
        }
    }

    /// The link dropped: ids and icons belonged to it.
    pub fn clear(&mut self) {
        self.library.apps.clear();
        self.library.notice = None;
        self.icons.clear();
        self.library.revision += 1;
    }

    pub fn snapshot(&self) -> Arc<Library> {
        Arc::new(self.library.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Launch(u32),
    Stop(u32),
}

impl Request {
    pub fn id(self) -> u32 {
        match self {
            Request::Launch(id) | Request::Stop(id) => id,
        }
    }

    pub fn message(self) -> Message {
        match self {
            Request::Launch(id) => Message::LaunchApp { id },
            Request::Stop(id) => Message::StopApp { id },
        }
    }

    fn pack(self) -> u64 {
        match self {
            Request::Launch(id) => 1 << 32 | u64::from(id),
            Request::Stop(id) => 2 << 32 | u64::from(id),
        }
    }

    fn unpack(word: u64) -> Option<Self> {
        let id = word as u32;
        match word >> 32 {
            1 => Some(Request::Launch(id)),
            2 => Some(Request::Stop(id)),
            _ => None,
        }
    }
}

/// One pending request, lock-free; a newer request replaces one not yet sent, as the wearer's
/// latest choice is the one that counts.
#[derive(Default)]
pub struct Requests(AtomicU64);

impl Requests {
    pub fn ask(&self, request: Request) {
        self.0.store(request.pack(), Ordering::Release);
    }

    pub fn take(&self) -> Option<Request> {
        Request::unpack(self.0.swap(0, Ordering::AcqRel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(id: u32, name: &str, running: bool) -> LibraryApp {
        LibraryApp {
            id,
            name: name.into(),
            running,
            in_front: false,
        }
    }

    fn icon(id: u32) -> Message {
        Message::AppIcon {
            id,
            size: 2,
            rgba: vec![9; 16],
        }
    }

    #[test]
    fn a_list_replaces_the_one_before_it() {
        let mut shelf = Shelf::default();
        assert!(shelf.apply(&Message::Library(vec![listed(1, "Kenbu", false)])));
        assert!(shelf.apply(&Message::Library(vec![listed(2, "Godot", true)])));
        let library = shelf.snapshot();
        assert_eq!(library.apps.len(), 1);
        assert_eq!(library.apps[0].name, "Godot");
        assert!(library.apps[0].running);
    }

    #[test]
    fn icons_attach_to_their_app_and_survive_a_new_list() {
        let mut shelf = Shelf::default();
        shelf.apply(&Message::Library(vec![listed(1, "Kenbu", false)]));
        assert!(shelf.apply(&icon(1)));
        assert_eq!(shelf.snapshot().apps[0].icon.as_ref().unwrap().size, 2);
        shelf.apply(&Message::Library(vec![
            listed(1, "Kenbu", true),
            listed(2, "B", false),
        ]));
        let library = shelf.snapshot();
        assert!(library.apps[0].icon.is_some(), "kept across lists");
        assert!(library.apps[1].icon.is_none());
    }

    #[test]
    fn an_icon_before_its_list_is_kept_and_one_for_a_dropped_app_is_not() {
        let mut shelf = Shelf::default();
        shelf.apply(&icon(3));
        shelf.apply(&Message::Library(vec![listed(3, "C", false)]));
        assert!(shelf.snapshot().apps[0].icon.is_some());
        shelf.apply(&Message::Library(vec![]));
        shelf.apply(&Message::Library(vec![listed(3, "C", false)]));
        assert!(shelf.snapshot().apps[0].icon.is_none());
    }

    #[test]
    fn an_icon_whose_pixels_do_not_match_its_size_is_ignored() {
        let mut shelf = Shelf::default();
        shelf.apply(&Message::Library(vec![listed(1, "A", false)]));
        let bad = Message::AppIcon {
            id: 1,
            size: 4,
            rgba: vec![0; 16],
        };
        assert!(!shelf.apply(&bad));
        assert!(shelf.snapshot().apps[0].icon.is_none());
    }

    #[test]
    fn every_notice_is_new_even_with_the_same_text() {
        let mut shelf = Shelf::default();
        let notice = Message::AppNotice {
            id: 1,
            text: "could not start".into(),
        };
        shelf.apply(&notice);
        let first = shelf.snapshot().notice.clone().unwrap();
        shelf.apply(&notice);
        let second = shelf.snapshot().notice.clone().unwrap();
        assert!(second.seq > first.seq);
        assert_eq!(second.text, "could not start");
    }

    #[test]
    fn clearing_empties_everything_and_still_changes_the_revision() {
        let mut shelf = Shelf::default();
        shelf.apply(&Message::Library(vec![listed(1, "A", true)]));
        shelf.apply(&icon(1));
        let before = shelf.snapshot().revision;
        shelf.clear();
        let after = shelf.snapshot();
        assert!(after.apps.is_empty() && after.notice.is_none());
        assert!(after.revision > before);
        shelf.apply(&Message::Library(vec![listed(1, "A", true)]));
        assert!(
            shelf.snapshot().apps[0].icon.is_none(),
            "icons went with the link"
        );
    }

    #[test]
    fn other_messages_are_not_the_shelf_s() {
        let mut shelf = Shelf::default();
        assert!(!shelf.apply(&Message::StreamEnded));
        assert_eq!(shelf.snapshot().revision, 0);
    }

    #[test]
    fn the_mailbox_holds_the_latest_request_once() {
        let requests = Requests::default();
        assert_eq!(requests.take(), None);
        requests.ask(Request::Launch(7));
        requests.ask(Request::Stop(u32::MAX));
        assert_eq!(requests.take(), Some(Request::Stop(u32::MAX)));
        assert_eq!(requests.take(), None);
        requests.ask(Request::Launch(0));
        assert_eq!(requests.take(), Some(Request::Launch(0)));
        assert_eq!(
            Request::Launch(5).message(),
            Message::LaunchApp { id: 5 },
            "on the wire"
        );
    }
}
