//! The headset-facing half of OpenLoop: transports, tracking, composition and encoding. `openloopd`
//! runs the link; the app still composites and encodes until R2 S3. See `docs/ARCHITECTURE.md`.

#[cfg(target_os = "macos")]
pub mod compositor;
#[cfg(target_os = "macos")]
pub mod encoder;
pub mod headset;
pub mod latency;
pub mod link;
pub mod pose;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod shared;
pub mod stats;
pub mod time;
pub mod video;

pub use headset::{Change, Headset, HeadsetState, Observer, PIPELINE_LATENCY_NS, Reply, Tracked};
pub use latency::DisplayLatency;
pub use link::{
    Carried, Interfaces, Link, NcmTransport, Route, Scoped, Traffic, Transport, UsbTransport,
};
