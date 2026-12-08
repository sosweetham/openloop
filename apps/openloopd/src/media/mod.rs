//! The wearer's media on this computer, browsed and played in the headset (docs/ARCHITECTURE.md
//! § Media): the home folder and the drives, listed a folder at a time; pictures of photos,
//! movies and songs; movies and songs played. One thread answers the headset, two make
//! pictures, and each playback has its own. Media is only ever read: every file is opened
//! read-only, on a drive without touching its access time, and what OpenLoop makes of it is
//! kept in its own cache.

pub mod mkv;
pub mod nal;
pub mod pgs;
pub mod picture;
pub mod places;
pub mod player;
pub mod probe;
pub mod quality;
pub mod sidecar;
pub mod srt;
pub mod tools;
pub mod tracks;
pub mod vobsub;

use std::collections::VecDeque;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

use openloop_protocol::{
    MAX_PICTURE_BYTES, MediaControl, MediaHealth, MediaKind, MediaListing, MediaPicture, Message,
    StreamQuality, TrackChoice,
};
use openloop_stream::Headset;

use self::picture::Pictures;
use self::places::{Allowed, Places, kind_of};
use self::player::Context;
use self::tools::{Encoder, Tools};
use crate::log;

/// Picture requests waiting; past this the oldest, long scrolled away, are dropped.
const MAX_PICTURE_JOBS: usize = 64;
const PICTURE_WORKERS: usize = 2;

/// What a playback is told while it plays.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerInput {
    Control(MediaControl),
    Tracks(TrackChoice),
    Quality(StreamQuality),
    Health(MediaHealth),
}

/// What the media service is told.
#[derive(Debug)]
pub enum Event {
    /// The headset's `BrowseMedia`, `FetchPicture`, `PlayMedia`, or a request about a playback,
    /// sent over link number `link` (`HeadsetState::link`).
    Request { request: Box<Message>, link: u64 },
    /// The link came or went, and `link` is the new number: whatever plays stops, and a request
    /// from an earlier link is dropped.
    Link { link: u64 },
}

/// Starts the media service. `playing` is the playback that holds the headset's sound, 0 for
/// none, which the apps' sound waits for.
pub fn start(headset: Arc<Headset>, playing: Arc<AtomicU32>, gpu: Option<String>) -> Sender<Event> {
    let (events, receiver) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("openloopd-media".into())
        .spawn(move || serve(&headset, playing, &receiver, gpu.as_deref()));
    if let Err(e) = spawned {
        log!("cannot start the media service: {e}");
    }
    events
}

fn serve(
    headset: &Arc<Headset>,
    playing: Arc<AtomicU32>,
    events: &Receiver<Event>,
    gpu: Option<&str>,
) {
    let places = Places::for_user().map_err(|e| format!("The home folder cannot be found: {e}"));
    let tools = Tools::find(gpu);
    match &tools {
        Ok(tools) => log!(
            "media: {} converts with {}",
            tools.ffmpeg.display(),
            match &tools.encoder {
                Some(Encoder::Vaapi { node, main10 }) => format!(
                    "VA-API on {}, {}",
                    node.display(),
                    if *main10 {
                        "keeping HDR as HEVC Main 10"
                    } else {
                        "to H.264 alone"
                    }
                ),
                Some(Encoder::VideoToolbox) => "VideoToolbox".to_owned(),
                None => "the CPU".to_owned(),
            }
        ),
        Err(e) => log!("media: {e}; pictures and playback are off until it is installed"),
    }
    let (ctx, unavailable) = match (&places, tools) {
        (Ok(places), Ok(tools)) => {
            let ctx = Context::new(headset.clone(), places.clone(), tools, playing);
            (Some(Arc::new(ctx)), String::new())
        }
        (Err(e), _) => (None, e.clone()),
        (_, Err(e)) => (None, format!("Pictures and playback need {e}")),
    };
    let jobs = ctx.as_ref().map(|ctx| {
        let pictures = Arc::new(Pictures::new(
            ctx.tools.clone(),
            openloop_control::media_cache_dir(),
        ));
        let jobs = Arc::new(Jobs::default());
        for _ in 0..PICTURE_WORKERS {
            let (jobs, pictures, ctx) = (jobs.clone(), pictures.clone(), ctx.clone());
            let spawned = thread::Builder::new()
                .name("openloopd-pictures".into())
                .spawn(move || make_pictures(&jobs, &pictures, &ctx));
            if let Err(e) = spawned {
                log!("cannot start a picture worker: {e}");
            }
        }
        jobs
    });
    let mut player: Option<Sender<PlayerInput>> = None;
    let mut latest = 0;
    for event in events {
        let (request, link) = match event {
            Event::Link { link } => {
                latest = link;
                if let Some(ctx) = &ctx {
                    ctx.silence();
                }
                player = None;
                if let Some(jobs) = &jobs {
                    jobs.clear();
                }
                continue;
            }
            // A request that crossed a new link's arrival belongs to a headset no longer here.
            Event::Request { link, .. } if link != latest => continue,
            Event::Request { request, link } => (*request, link),
        };
        match request {
            Message::BrowseMedia { request, path } => {
                if let Some(jobs) = &jobs {
                    jobs.clear();
                }
                let listing = match &places {
                    Ok(places) => browse(places, request, &path),
                    Err(note) => MediaListing {
                        request,
                        path,
                        note: note.clone(),
                        ..MediaListing::default()
                    },
                };
                headset.send_on(link, &Message::MediaListing(listing));
            }
            Message::FetchPicture {
                request,
                path,
                size,
            } => {
                let job = match (&ctx, &jobs) {
                    (Some(ctx), Some(jobs)) => ctx.places.resolve(&path).map(|path| {
                        (
                            jobs,
                            Job {
                                request,
                                path,
                                size,
                                link,
                            },
                        )
                    }),
                    _ => Err(unavailable.clone()),
                };
                match job {
                    Ok((jobs, job)) => jobs.push(job),
                    Err(note) => {
                        headset.send_on(
                            link,
                            &Message::MediaPicture(MediaPicture {
                                request,
                                jpeg: Vec::new(),
                                note,
                            }),
                        );
                    }
                }
            }
            Message::PlayMedia {
                path,
                start_ms,
                prefs,
            } => {
                let Some(ctx) = &ctx else {
                    headset.send_on(
                        link,
                        &Message::MediaEnded {
                            session: 0,
                            note: unavailable.clone(),
                        },
                    );
                    continue;
                };
                // A new playback number first, so the one playing stops without a word.
                let session = ctx.begin();
                player = None;
                match playable(&ctx.places, &path) {
                    Ok(path) => {
                        player = Some(player::start(ctx.clone(), session, path, start_ms, prefs));
                    }
                    Err(note) => ctx.end(session, &note),
                }
            }
            Message::ControlMedia { session, control } => {
                to_player(
                    ctx.as_deref(),
                    player.as_ref(),
                    session,
                    PlayerInput::Control(control),
                );
            }
            Message::ChooseTracks { session, choice } => {
                to_player(
                    ctx.as_deref(),
                    player.as_ref(),
                    session,
                    PlayerInput::Tracks(choice),
                );
            }
            Message::SetMediaQuality { session, quality } => {
                to_player(
                    ctx.as_deref(),
                    player.as_ref(),
                    session,
                    PlayerInput::Quality(quality),
                );
            }
            Message::MediaHealth(health) => {
                to_player(
                    ctx.as_deref(),
                    player.as_ref(),
                    health.session,
                    PlayerInput::Health(health),
                );
            }
            other => log!("media: not a media request: {other:?}"),
        }
    }
}

/// Hands `input` to the playback, if `session` is the current one.
fn to_player(
    ctx: Option<&Context>,
    player: Option<&Sender<PlayerInput>>,
    session: u32,
    input: PlayerInput,
) {
    if let (Some(ctx), Some(player)) = (ctx, player)
        && ctx.is_current(session)
    {
        let _ = player.send(input);
    }
}

fn browse(places: &Places, request: u32, path: &str) -> MediaListing {
    if path.is_empty() {
        return places.list_places(request);
    }
    match places.resolve(path) {
        Ok(dir) => places.list(request, &dir),
        Err(note) => MediaListing {
            request,
            path: path.to_owned(),
            note,
            ..MediaListing::default()
        },
    }
}

fn playable(places: &Places, path: &str) -> Result<Allowed, String> {
    let allowed = places.resolve(path)?;
    match kind_of(&allowed.text()) {
        Some(MediaKind::Video | MediaKind::Audio) => Ok(allowed),
        _ => Err(format!("{path} is not a movie or a song")),
    }
}

struct Job {
    request: u32,
    path: Allowed,
    size: u16,
    /// The link that asked; the picture goes to no other.
    link: u64,
}

/// Picture requests, newest first: the wearer is looking at what they asked for last.
#[derive(Default)]
struct Jobs {
    queue: Mutex<VecDeque<Job>>,
    ready: Condvar,
}

impl Jobs {
    fn push(&self, job: Job) {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        if queue.len() >= MAX_PICTURE_JOBS {
            queue.pop_front();
        }
        queue.push_back(job);
        self.ready.notify_one();
    }

    fn clear(&self) {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn take(&self) -> Job {
        let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(job) = queue.pop_back() {
                return job;
            }
            queue = self
                .ready
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

fn make_pictures(jobs: &Jobs, pictures: &Pictures, ctx: &Context) {
    loop {
        let job = jobs.take();
        let (jpeg, note) = match pictures.picture(&ctx.places, &job.path, job.size) {
            Ok(jpeg) if jpeg.len() <= MAX_PICTURE_BYTES => (jpeg, String::new()),
            Ok(_) => (Vec::new(), "The picture is too large to send".to_owned()),
            Err(note) => (Vec::new(), note),
        };
        ctx.headset.send_on(
            job.link,
            &Message::MediaPicture(MediaPicture {
                request: job.request,
                jpeg,
                note,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(request: u32) -> Job {
        Job {
            request,
            path: Allowed {
                path: "/".into(),
                place: "/".into(),
                drive: false,
            },
            size: 256,
            link: 1,
        }
    }

    #[test]
    fn pictures_are_made_newest_first_and_the_oldest_dropped() {
        let jobs = Jobs::default();
        for request in 0..MAX_PICTURE_JOBS as u32 + 2 {
            jobs.push(job(request));
        }
        assert_eq!(jobs.take().request, MAX_PICTURE_JOBS as u32 + 1);
        assert_eq!(jobs.take().request, MAX_PICTURE_JOBS as u32);
        let left = jobs.queue.lock().unwrap().len();
        assert_eq!(left, MAX_PICTURE_JOBS - 2, "two dropped, two taken");
        assert_eq!(jobs.queue.lock().unwrap().front().unwrap().request, 2);
        jobs.clear();
        assert!(jobs.queue.lock().unwrap().is_empty());
    }
}
