//! OpenLoop's OpenXR runtime: the library the Khronos loader loads through the
//! runtime manifest. See `docs/ARCHITECTURE.md`.
//!
//! macOS only, for now: it renders through `XR_KHR_metal_enable` and reaches `openloopd` over
//! NSXPC, and has no Vulkan swapchains or Linux transport yet.
#![cfg(target_os = "macos")]

mod actions;
mod convert;
mod dispatch;
mod extensions;
mod ffi;
mod frame;
mod generated;
mod handles;
mod instance;
mod link;
mod negotiate;
mod session;
mod space;
mod state;
mod strings;
mod swapchain;
mod system;
#[cfg(test)]
mod testing;
mod version;

pub use negotiate::xrNegotiateLoaderRuntimeInterface;
