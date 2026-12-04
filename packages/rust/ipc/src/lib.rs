//! The contract between the runtime and `openloopd`: the control plane (NSXPC on macOS, a Unix
//! socket on Linux), the shared-memory session region both processes map, and the wait-free
//! primitives the region is built from. See `docs/ARCHITECTURE.md` § Runtime ↔ openloopd.
//!
//! Everything in the region is written by exactly one process, and each side treats what the
//! other wrote as untrusted: a misbehaving peer can feed garbage or stall its own stream, never
//! make the reader block, panic or touch memory outside the region.
#![cfg(any(target_os = "macos", target_os = "linux"))]

mod access_unit;
pub mod control;
mod doorbell;
mod pod;
pub mod records;
mod region;
mod ring;
mod snapshot;
#[doc(hidden)]
pub mod testing;
#[cfg(target_os = "macos")]
pub mod xpc;

pub use access_unit::{AccessUnitRing, AuConsumer, AuProducer, AuWriter, PopError};
pub use doorbell::{Doorbell, Wake, now_ns};
pub use pod::Pod;
pub use region::{
    AU_SLOT_BYTES, AU_SLOTS, AccessUnits, Events, LAYOUT_FINGERPRINT, RegionError, RegionHandle,
    RegionInfo, SessionLayout, SessionRegion, SharedMemory, Zeroable, Zeroed,
};
pub use ring::{Consumer, Corrupt, Producer, PushError, SpscRing};
pub use snapshot::{Publisher, ReadError, Snapshots, Versioned};

/// Bumped on any incompatible change to the NSXPC protocol or the session region. The runtime
/// and `openloopd` refuse each other across versions.
pub const IPC_VERSION: u32 = 1;

/// `openloopd`'s Mach service, registered by its launchd plist; on Linux, the name of its socket
/// in `socket_dir()`.
pub const SERVICE_NAME: &str = "dev.openloop.openloopd";

/// Points the runtime at another `openloopd`'s service, such as a test agent's. On Linux a value
/// with a `/` in it is the socket's path.
pub const SERVICE_VAR: &str = "OPENLOOP_SERVICE";

/// `openloopd`'s code-signing identifier, which the runtime pins.
pub const OPENLOOPD_IDENTIFIER: &str = "dev.openloop.openloopd";

/// The Apple Development team whose certificate signs `openloopd`: `OPENLOOP_TEAM_ID` at build time
/// (build.rs, set by scripts/signing.sh), empty when the build had none.
pub const TEAM_ID: &str = env!("OPENLOOP_TEAM_ID");

/// What `openloopd`'s signature must satisfy before the runtime exchanges anything with it
/// (csreq(1), TN3127): any process of the user's can register a Mach service name, but only the
/// team that built OpenLoop can sign this identifier. A build without a team checks the identifier
/// alone.
pub fn openloopd_requirement() -> String {
    if TEAM_ID.is_empty() {
        format!("identifier \"{OPENLOOPD_IDENTIFIER}\"")
    } else {
        format!(
            "identifier \"{OPENLOOPD_IDENTIFIER}\" and anchor apple generic \
             and certificate leaf[subject.OU] = \"{TEAM_ID}\""
        )
    }
}

/// The service the runtime connects to: [`SERVICE_VAR`] if set and non-empty, else
/// [`SERVICE_NAME`].
pub fn service_name() -> String {
    std::env::var(SERVICE_VAR)
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| SERVICE_NAME.to_owned())
}

/// Where `openloopd`'s sockets live: `$XDG_RUNTIME_DIR/openloop`, a folder only this user can
/// enter, else `/tmp/openloop-<uid>`.
#[cfg(target_os = "linux")]
pub fn socket_dir() -> std::path::PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => std::path::PathBuf::from(dir).join("openloop"),
        // `/tmp` itself, not `temp_dir()`: `TMPDIR` can differ between the daemon's environment
        // and an app's, and the two must agree on the path.
        None => {
            // SAFETY: no preconditions.
            let uid = unsafe { libc::geteuid() };
            std::path::PathBuf::from(format!("/tmp/openloop-{uid}"))
        }
    }
}

/// The socket a service listens on: `service` itself when it is a path, else `<service>.sock`
/// in [`socket_dir`].
#[cfg(target_os = "linux")]
pub fn socket_path(service: &str) -> std::path::PathBuf {
    if service.contains('/') {
        std::path::PathBuf::from(service)
    } else {
        socket_dir().join(format!("{service}.sock"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_requirement_names_the_identifier_and_team() {
        let requirement = super::openloopd_requirement();
        assert!(requirement.contains(super::OPENLOOPD_IDENTIFIER));
        assert!(requirement.contains(super::TEAM_ID));
    }
}
