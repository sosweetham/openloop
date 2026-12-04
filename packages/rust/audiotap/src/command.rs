//! What a source's thread is told: by `AudioCapture`, and on macOS by the HAL's property
//! listeners.

/// A property the tap's control thread listens to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum Watch {
    ProcessList,
    ServiceRestarted,
    TapFormat,
    SampleRate,
    DeviceAlive,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum Command {
    Capture(i32),
    Stop,
    Changed(Watch),
    Shutdown,
}
