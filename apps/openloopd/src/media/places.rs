//! Which of the Mac's folders the headset may see, and how they are read (docs/ARCHITECTURE.md
//! § Media): the home folder and removable drives, never a hidden entry, and of their files only
//! media. Nothing here writes, and everything is opened read-only without updating access times,
//! so browsing leaves a drive exactly as it was.

use std::cmp::Ordering;
use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use openloop_protocol::{MediaEntry, MediaKind, MediaListing};

const VIDEO: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "wmv", "webm", "ts", "m2ts", "mts", "mpg", "mpeg", "3gp",
    "3g2", "flv", "ogv", "vob", "divx", "asf", "rmvb",
];
/// `egg` is Beat Saber's name for a song's Ogg Vorbis.
const AUDIO: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "m4b", "aac", "wav", "wma", "aiff", "aif", "ape",
    "wv", "mka", "ac3", "dts", "mpc", "tta", "egg",
];
const IMAGE: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff",
    "jxl",
];
/// Artwork media players keep beside movies and songs. It is hidden where there are any, since
/// it is shown as their pictures instead.
const ART: &[&str] = &[
    "thumb",
    "poster",
    "fanart",
    "banner",
    "landscape",
    "clearlogo",
    "clearart",
    "discart",
    "logo",
    "keyart",
    "folder",
    "cover",
    "front",
    "back",
    "albumart",
    "albumartsmall",
];
/// Folders a drive keeps for an operating system.
const SYSTEM: &[&str] = &["System Volume Information", "lost+found", "RECYCLER"];
/// Folders in the home folder the places list, where they exist.
const WELL_KNOWN: &[&str] = &["Pictures", "Videos", "Movies", "Music", "Downloads"];

/// The media kind a file's name says it is.
pub fn kind_of(name: &str) -> Option<MediaKind> {
    let (_, extension) = name.rsplit_once('.')?;
    let extension = extension.to_ascii_lowercase();
    let is = |list: &[&str]| list.contains(&extension.as_str());
    if is(VIDEO) {
        Some(MediaKind::Video)
    } else if is(AUDIO) {
        Some(MediaKind::Audio)
    } else if is(IMAGE) {
        Some(MediaKind::Image)
    } else {
        None
    }
}

/// A name the headset never sees: hidden, or an operating system's.
fn concealed(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('$') || SYSTEM.contains(&name)
}

/// A path the headset may open: canonical, under a place, with nothing hidden on the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    pub path: PathBuf,
    /// The home folder or the drive it lies under.
    pub place: PathBuf,
    /// On a removable drive, which is never touched in a way that could change it, access
    /// times included.
    pub drive: bool,
}

impl Allowed {
    pub fn text(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }
}

#[derive(Clone, Debug)]
pub struct Places {
    home: PathBuf,
    /// Folders whose subfolders are mounted drives.
    mounts: Vec<PathBuf>,
}

impl Places {
    /// The user's home folder, and their drives as udisks (/run/media/<user>), older mounters
    /// (/media/<user>) and macOS (/Volumes) mount them, or as `MEDIA_MOUNTS_VAR` says.
    pub fn for_user() -> io::Result<Places> {
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .ok_or_else(|| io::Error::other("HOME is not set"))?;
        let mounts = if let Some(mounts) =
            std::env::var_os(openloop_control::MEDIA_MOUNTS_VAR).filter(|m| !m.is_empty())
        {
            std::env::split_paths(&mounts).collect()
        } else if cfg!(target_os = "macos") {
            vec![PathBuf::from("/Volumes")]
        } else {
            let user = user_name()?;
            vec![
                Path::new("/run/media").join(&user),
                Path::new("/media").join(&user),
            ]
        };
        Places::new(PathBuf::from(home), mounts)
    }

    pub fn new(home: PathBuf, mounts: Vec<PathBuf>) -> io::Result<Places> {
        Ok(Places {
            home: home.canonicalize()?,
            mounts: mounts
                .iter()
                .filter_map(|m| m.canonicalize().ok())
                .collect(),
        })
    }

    /// The drives mounted now: each mount folder's subfolders that are mount points.
    pub fn drives(&self) -> Vec<PathBuf> {
        let mut drives = Vec::new();
        for mount in &self.mounts {
            let Ok(device) = stat(mount).map(|s| s.st_dev) else {
                continue;
            };
            // A mount folder is the system's, in memory: it is read as any folder is.
            let Ok(names) = read_names(mount) else {
                continue;
            };
            for name in names {
                if concealed(&name) {
                    continue;
                }
                let path = mount.join(&name);
                // macOS links the boot volume into /Volumes.
                let Ok(path) = path.canonicalize() else {
                    continue;
                };
                if path.parent() != Some(mount.as_path()) {
                    continue;
                }
                if stat(&path).is_ok_and(|s| is_dir(&s) && s.st_dev != device) {
                    drives.push(path);
                }
            }
        }
        drives.sort_by(|a, b| natural(&a.to_string_lossy(), &b.to_string_lossy()));
        drives
    }

    /// `text` as a path the headset may open, or why not.
    pub fn resolve(&self, text: &str) -> Result<Allowed, String> {
        let refused = || format!("{text} is not in the home folder or on a drive");
        if !text.starts_with('/') || text.contains('\0') {
            return Err(refused());
        }
        let path = Path::new(text)
            .canonicalize()
            .map_err(|e| format!("{text}: {e}"))?;
        let (place, drive) = match self.drives().into_iter().find(|d| path.starts_with(d)) {
            Some(drive) => (drive, true),
            None if path.starts_with(&self.home) => (self.home.clone(), false),
            None => return Err(refused()),
        };
        let below = path.strip_prefix(&place).expect("checked above");
        if below.iter().any(|part| concealed(&part.to_string_lossy())) {
            return Err(refused());
        }
        Ok(Allowed { path, place, drive })
    }

    /// The home folder, its well-known folders and the drives.
    pub fn list_places(&self, request: u32) -> MediaListing {
        let mut entries = vec![folder("Home", &self.home, MediaKind::Folder)];
        for name in WELL_KNOWN {
            let path = self.home.join(name);
            if stat(&path).is_ok_and(|s| is_dir(&s)) {
                entries.push(folder(name, &path, MediaKind::Folder));
            }
        }
        for drive in self.drives() {
            let name = drive
                .file_name()
                .map_or_else(|| drive.to_string_lossy(), |n| n.to_string_lossy())
                .into_owned();
            entries.push(folder(&name, &drive, MediaKind::Drive));
        }
        MediaListing {
            request,
            title: "Places".into(),
            entries,
            ..MediaListing::default()
        }
    }

    /// Lists folder `dir`: its folders and media, folders first, in natural order.
    pub fn list(&self, request: u32, dir: &Allowed) -> MediaListing {
        let title = if dir.path == self.home {
            "Home".to_owned()
        } else {
            dir.path
                .file_name()
                .map_or_else(|| dir.text(), |n| n.to_string_lossy().into_owned())
        };
        let parent = if dir.path == dir.place {
            String::new()
        } else {
            dir.path
                .parent()
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
        };
        let mut listing = MediaListing {
            request,
            path: dir.text(),
            title,
            parent,
            ..MediaListing::default()
        };
        match self.entries(dir) {
            Ok((entries, skipped)) => {
                let total = entries.len();
                listing.entries = entries;
                let kept = listing.sendable();
                listing.entries.truncate(kept);
                if total > kept {
                    listing.note = format!("Showing the first {kept} of {total}");
                } else if skipped > 0 {
                    listing.note = format!("{skipped} names could not be shown");
                }
            }
            Err(e) => listing.note = format!("This folder cannot be read: {e}"),
        }
        listing
    }

    /// The names in folder `dir` that may be shown, read as [`open`] reads.
    pub fn names_in(&self, dir: &Allowed) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for_each_name(open(dir, true)?, |_, name| {
            if let Some(name) = name.to_str().filter(|n| !concealed(n)) {
                names.push(name.to_owned());
            }
        })?;
        names.sort_by(|a, b| natural(a, b));
        Ok(names)
    }

    /// `dir`'s entries and how many names were not valid text.
    fn entries(&self, dir: &Allowed) -> io::Result<(Vec<MediaEntry>, usize)> {
        let fd = open(dir, true)?;
        let mut entries = Vec::new();
        let mut skipped = 0;
        for_each_name(fd, |dirfd, name| {
            let Some(name) = name.to_str() else {
                skipped += 1;
                return;
            };
            if concealed(name) {
                return;
            }
            let Ok(mut st) = stat_at(dirfd, name) else {
                return;
            };
            let path = dir.path.join(name);
            if is_link(&st) {
                // A link is shown as what it points at, if that may be shown at all.
                let Some(target) = path
                    .to_str()
                    .and_then(|p| self.resolve(p).ok())
                    .and_then(|t| stat(&t.path).ok())
                else {
                    return;
                };
                st = target;
            }
            let kind = if is_dir(&st) {
                MediaKind::Folder
            } else if is_file(&st) {
                match kind_of(name) {
                    Some(kind) => kind,
                    None => return,
                }
            } else {
                return;
            };
            entries.push(MediaEntry {
                name: name.to_owned(),
                path: path.to_string_lossy().into_owned(),
                kind,
                size: if kind == MediaKind::Folder {
                    0
                } else {
                    st.st_size as u64
                },
            });
        })?;
        hide_art(&mut entries);
        entries.sort_by(|a, b| {
            (!a.kind.is_folder())
                .cmp(&!b.kind.is_folder())
                .then_with(|| natural(&a.name, &b.name))
        });
        Ok((entries, skipped))
    }
}

fn folder(name: &str, path: &Path, kind: MediaKind) -> MediaEntry {
    MediaEntry {
        name: name.to_owned(),
        path: path.to_string_lossy().into_owned(),
        kind,
        size: 0,
    }
}

/// Drops the artwork beside movies and songs: `poster.jpg`, `cover.png`, and Kodi's
/// `<movie>-poster.jpg` or `<movie>.jpg` for a `<movie>.mkv`.
fn hide_art(entries: &mut Vec<MediaEntry>) {
    let stems: Vec<String> = entries
        .iter()
        .filter(|e| matches!(e.kind, MediaKind::Video | MediaKind::Audio))
        .map(|e| stem(&e.name).to_lowercase())
        .collect();
    if stems.is_empty() {
        return;
    }
    entries.retain(|e| {
        if e.kind != MediaKind::Image {
            return true;
        }
        let name = stem(&e.name).to_lowercase();
        let art = |s: &str| ART.contains(&s) || s.starts_with("albumart");
        let beside = stems.iter().any(|s| {
            name == *s
                || name
                    .strip_prefix(s.as_str())
                    .and_then(|rest| rest.strip_prefix('-'))
                    .is_some_and(art)
        });
        !(art(&name) || beside)
    });
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Case-insensitive, with runs of digits compared as numbers: "Episode 2" before "Episode 10".
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let (tx, ty) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(target_os = "linux")]
const NO_ATIME: libc::c_int = libc::O_NOATIME;
// macOS has no such flag; a read there leaves the access time to the volume's own policy.
#[cfg(not(target_os = "linux"))]
const NO_ATIME: libc::c_int = 0;

/// How the folders on the way to a file are opened: only to look up the next name in, which
/// reads nothing and so moves no access time. Linux needs no read permission for that.
#[cfg(target_os = "linux")]
const ON_THE_WAY: libc::c_int =
    libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
#[cfg(not(target_os = "linux"))]
const ON_THE_WAY: libc::c_int =
    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

/// Opens `allowed` to read, never to write, without updating its access time. Off a drive the
/// kernel lets only a file's owner ask that; the home folder's few files of other owners are
/// then opened plainly, but a drive's never are.
///
/// The path is walked one name at a time from its place, none of them followed if it is a
/// link: [`Places::resolve`] found none, and one put there since leads nowhere.
pub fn open(allowed: &Allowed, directory: bool) -> io::Result<OwnedFd> {
    let mut names = Vec::new();
    let below = allowed
        .path
        .strip_prefix(&allowed.place)
        .map_err(|_| io::Error::other("not under its place"))?;
    for part in below.components() {
        match part {
            std::path::Component::Normal(name) => names.push(CString::new(name.as_bytes())?),
            _ => return Err(io::Error::other("not a canonical path")),
        }
    }
    let place = CString::new(allowed.place.as_os_str().as_bytes())?;
    let (folder, name) = match names.pop() {
        None => (None, place),
        Some(last) => {
            let mut folder = open_raw(libc::AT_FDCWD, &place, ON_THE_WAY)?;
            for name in &names {
                folder = open_raw(folder.as_raw_fd(), name, ON_THE_WAY)?;
            }
            (Some(folder), last)
        }
    };
    let at = folder.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
    let mut flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    if directory {
        flags |= libc::O_DIRECTORY;
    }
    let fd = match open_raw(at, &name, flags | NO_ATIME) {
        Err(e) if e.raw_os_error() == Some(libc::EPERM) && !allowed.drive => {
            open_raw(at, &name, flags)?
        }
        opened => opened?,
    };
    if !directory {
        // SAFETY: plain out-pointer.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `fd` is open; `st` is valid for writes.
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if !is_file(&st) {
            return Err(io::Error::other("not a file"));
        }
    }
    Ok(fd)
}

fn open_raw(at: libc::c_int, path: &CStr, flags: libc::c_int) -> io::Result<OwnedFd> {
    // SAFETY: `at` is open or AT_FDCWD; `path` is NUL-terminated; openat makes a new
    // descriptor or fails.
    let fd = unsafe { libc::openat(at, path.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and is owned by nobody else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Calls `each` with the directory's descriptor and every name in it but `.` and `..`; a folder
/// that fails part way is an error, not a shorter list.
fn for_each_name(
    fd: OwnedFd,
    mut each: impl FnMut(libc::c_int, &std::ffi::OsStr),
) -> io::Result<()> {
    use std::os::fd::IntoRawFd;
    let raw = fd.into_raw_fd();
    // SAFETY: `raw` is an open directory descriptor; on success the stream owns it.
    let dir = unsafe { libc::fdopendir(raw) };
    if dir.is_null() {
        let e = io::Error::last_os_error();
        // SAFETY: fdopendir failed, so `raw` is still ours to close.
        unsafe { libc::close(raw) };
        return Err(e);
    }
    let read = loop {
        // readdir returns null both at the end and on failure, telling them apart by errno.
        set_errno(0);
        // SAFETY: `dir` is an open stream.
        let entry = unsafe { libc::readdir(dir) };
        if entry.is_null() {
            let e = io::Error::last_os_error();
            break if e.raw_os_error() == Some(0) {
                Ok(())
            } else {
                Err(e)
            };
        }
        // SAFETY: `d_name` is NUL-terminated within the entry readdir returned.
        let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) };
        let name = std::ffi::OsStr::from_bytes(name.to_bytes());
        if name == "." || name == ".." {
            continue;
        }
        // SAFETY: `dir` is open.
        each(unsafe { libc::dirfd(dir) }, name);
    };
    // SAFETY: `dir` is open and closed once, with its descriptor.
    unsafe { libc::closedir(dir) };
    read
}

fn set_errno(value: libc::c_int) {
    // SAFETY: the calling thread's errno, which is always there to write.
    unsafe {
        #[cfg(target_os = "linux")]
        {
            *libc::__errno_location() = value;
        }
        #[cfg(not(target_os = "linux"))]
        {
            *libc::__error() = value;
        }
    }
}

/// The names in `dir`, which is read as [`open`] reads a folder off a drive.
fn read_names(dir: &Path) -> io::Result<Vec<String>> {
    let allowed = Allowed {
        path: dir.to_path_buf(),
        place: dir.to_path_buf(),
        drive: false,
    };
    let mut names = Vec::new();
    for_each_name(open(&allowed, true)?, |_, name| {
        if let Some(name) = name.to_str() {
            names.push(name.to_owned());
        }
    })?;
    Ok(names)
}

fn stat(path: &Path) -> io::Result<libc::stat> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: plain out-pointer.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: NUL-terminated path; `st` is valid for writes.
    if unsafe { libc::stat(path.as_ptr(), &mut st) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(st)
}

fn stat_at(dirfd: libc::c_int, name: &str) -> io::Result<libc::stat> {
    let name = CString::new(name)?;
    // SAFETY: plain out-pointer.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `dirfd` is open; NUL-terminated name; `st` is valid for writes.
    if unsafe { libc::fstatat(dirfd, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(st)
}

fn is_dir(st: &libc::stat) -> bool {
    st.st_mode & libc::S_IFMT == libc::S_IFDIR
}

fn is_file(st: &libc::stat) -> bool {
    st.st_mode & libc::S_IFMT == libc::S_IFREG
}

fn is_link(st: &libc::stat) -> bool {
    st.st_mode & libc::S_IFMT == libc::S_IFLNK
}

/// Modification time and size: what makes a picture of a file stale.
pub fn identity(allowed: &Allowed) -> io::Result<(i64, i64, u64)> {
    let st = stat(&allowed.path)?;
    Ok((st.st_mtime, st.st_mtime_nsec, st.st_size as u64))
}

fn user_name() -> io::Result<String> {
    // SAFETY: plain out-pointers; getpwuid_r fills `pwd` from `buf`.
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut buf = vec![0 as libc::c_char; 4096];
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(
            libc::geteuid(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut found,
        );
        if rc != 0 || found.is_null() || pwd.pw_name.is_null() {
            return std::env::var("USER").map_err(|_| io::Error::other("who is this user?"));
        }
        Ok(CStr::from_ptr(pwd.pw_name).to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Tree {
            let dir =
                std::env::temp_dir().join(format!("openloop-places-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Tree(dir.canonicalize().unwrap())
        }

        fn file(&self, rel: &str, bytes: usize) -> &Self {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![7u8; bytes]).unwrap();
            self
        }

        fn dir(&self, rel: &str) -> &Self {
            fs::create_dir_all(self.0.join(rel)).unwrap();
            self
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(listing: &MediaListing) -> Vec<&str> {
        listing.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn a_folder_lists_its_folders_then_its_media_in_natural_order() {
        let home = Tree::new("order");
        home.dir("Shows")
            .dir(".secret")
            .file("Episode 10.mkv", 3)
            .file("Episode 2.mkv", 3)
            .file("notes.txt", 3)
            .file("song.FLAC", 3)
            .file("sea.jpg", 5)
            .file(".hidden.jpg", 3);
        let places = Places::new(home.0.clone(), vec![]).unwrap();
        let dir = places.resolve(home.0.to_str().unwrap()).unwrap();
        let listing = places.list(1, &dir);
        assert_eq!(
            names(&listing),
            [
                "Shows",
                "Episode 2.mkv",
                "Episode 10.mkv",
                "sea.jpg",
                "song.FLAC"
            ]
        );
        assert_eq!(listing.title, "Home");
        assert_eq!(listing.parent, "", "the home folder's parent is the places");
        let sea = &listing.entries[3];
        assert_eq!((sea.kind, sea.size), (MediaKind::Image, 5));
        assert_eq!(listing.entries[4].kind, MediaKind::Audio);
        assert_eq!(listing.note, "");
    }

    #[test]
    fn artwork_beside_movies_is_hidden_and_photos_alone_are_not() {
        let home = Tree::new("art");
        home.file("Film/Film (2001).mkv", 1)
            .file("Film/Film (2001)-poster.jpg", 1)
            .file("Film/Film (2001).jpg", 1)
            .file("Film/fanart.jpg", 1)
            .file("Film/behind the scenes.jpg", 1)
            .file("Album/01 Song.mp3", 1)
            .file("Album/cover.jpg", 1)
            .file("Album/AlbumArtSmall.jpg", 1)
            .file("Photos/poster.jpg", 1);
        let places = Places::new(home.0.clone(), vec![]).unwrap();
        let list = |rel: &str| {
            let dir = places.resolve(home.0.join(rel).to_str().unwrap()).unwrap();
            places.list(1, &dir)
        };
        assert_eq!(
            names(&list("Film")),
            ["behind the scenes.jpg", "Film (2001).mkv"]
        );
        assert_eq!(names(&list("Album")), ["01 Song.mp3"]);
        assert_eq!(names(&list("Photos")), ["poster.jpg"]);
        assert_eq!(list("Photos").parent, home.0.to_str().unwrap());
    }

    #[test]
    fn nothing_outside_the_places_or_hidden_resolves() {
        let home = Tree::new("resolve");
        home.file("Pictures/a.jpg", 1).file(".config/x.jpg", 1);
        let places = Places::new(home.0.clone(), vec![]).unwrap();
        let ok = places
            .resolve(home.0.join("Pictures/../Pictures/a.jpg").to_str().unwrap())
            .unwrap();
        assert_eq!(ok.path, home.0.join("Pictures/a.jpg"));
        assert!(!ok.drive);
        for refused in [
            "/etc/passwd".to_owned(),
            "relative/a.jpg".to_owned(),
            home.0.join(".config/x.jpg").to_string_lossy().into_owned(),
            home.0.join("Pictures/../..").to_string_lossy().into_owned(),
            "".to_owned(),
        ] {
            assert!(places.resolve(&refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_link_out_of_the_places_is_neither_listed_nor_opened() {
        let home = Tree::new("links");
        home.file("Pictures/a.jpg", 1);
        std::os::unix::fs::symlink("/etc", home.0.join("etc")).unwrap();
        std::os::unix::fs::symlink(home.0.join("Pictures"), home.0.join("Pics")).unwrap();
        let places = Places::new(home.0.clone(), vec![]).unwrap();
        let dir = places.resolve(home.0.to_str().unwrap()).unwrap();
        assert_eq!(names(&places.list(1, &dir)), ["Pics", "Pictures"]);
        assert!(
            places
                .resolve(home.0.join("etc").to_str().unwrap())
                .is_err()
        );
    }

    #[test]
    fn a_folder_swapped_for_a_link_once_resolved_is_not_followed() {
        let home = Tree::new("swap");
        let outside = Tree::new("swap-outside");
        home.file("Pictures/Trip/a.jpg", 1);
        outside.file("Trip/a.jpg", 1);
        let places = Places::new(home.0.clone(), vec![]).unwrap();
        let photo = places
            .resolve(home.0.join("Pictures/Trip/a.jpg").to_str().unwrap())
            .unwrap();
        assert!(open(&photo, false).is_ok());
        fs::rename(home.0.join("Pictures"), home.0.join("Moved")).unwrap();
        std::os::unix::fs::symlink(&outside.0, home.0.join("Pictures")).unwrap();
        assert!(open(&photo, false).is_err(), "the link is not followed");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn mounted_drives_are_places_and_their_files_open_read_only() {
        // A drive is a mount point: a subfolder of a mount folder on another device. /proc
        // and /dev are other devices than the temporary folder wherever these tests run.
        let mounts = Tree::new("mounts");
        let places = Places::new(mounts.0.clone(), vec![PathBuf::from("/")]).unwrap();
        let drives = places.drives();
        assert!(drives.contains(&PathBuf::from("/proc")), "{drives:?}");
        let root = stat(Path::new("/")).unwrap().st_dev;
        assert!(
            drives.iter().all(|d| stat(d).unwrap().st_dev != root),
            "only mount points: {drives:?}"
        );
        // A drive's file owned by someone else is not opened, not even without O_NOATIME.
        let version = places.resolve("/proc/version").unwrap();
        assert!(open(&version, false).is_err());
        // Our own process's files are ours, as a removable drive's are its user's.
        let status = places.resolve("/proc/self/status").unwrap();
        assert!(status.drive);
        assert_eq!(status.place, PathBuf::from("/proc"));
        let fd = open(&status, false).unwrap();
        // SAFETY: fcntl on an open descriptor.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        assert_eq!(flags & libc::O_ACCMODE, libc::O_RDONLY);
        // ffmpeg reads through this same open file, so its reads leave access times too.
        assert_ne!(
            flags & libc::O_NOATIME,
            0,
            "a drive's file is read without access times"
        );
        let listing = places.list_places(3);
        assert_eq!(listing.entries[0].name, "Home");
        assert!(
            listing
                .entries
                .iter()
                .any(|e| e.kind == MediaKind::Drive && e.name == "proc")
        );
    }

    #[test]
    fn natural_order_compares_numbers_by_value() {
        let mut names = ["b10", "B2", "a", "b1", "b01x", "10", "9"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["9", "10", "a", "b1", "b01x", "B2", "b10"]);
    }
}
