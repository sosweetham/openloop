//! End-to-end check of a OpenLoop build: Khronos's `hello_xr` renders on the runtime under test
//! while `openloop-fake-headset` stands in for the Quest on a loopback port the kernel picks. Run
//! through `scripts/e2e.sh`; see `docs/ARCHITECTURE.md` § Testing.
//!
//! In-process mode runs the headset link inside `hello_xr` (`OPENLOOP_INPROCESS=1`). OpenLoopd mode
//! runs `openloopd` under a throwaway launchd label, crashes one `hello_xr` mid-stream and starts
//! another on the same headset link.

#[cfg(target_os = "macos")]
mod e2e;
#[cfg(target_os = "macos")]
mod harness;
#[cfg(target_os = "macos")]
mod report;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    e2e::main()
}

/// The check drives `openloopd` through launchd and NSXPC, so elsewhere it fails rather than
/// passing having tested nothing.
#[cfg(not(target_os = "macos"))]
fn main() -> std::process::ExitCode {
    eprintln!("openloop-e2e: the end-to-end check runs on macOS only");
    std::process::ExitCode::FAILURE
}
