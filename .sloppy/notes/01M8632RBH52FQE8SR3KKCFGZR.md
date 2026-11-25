---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d9
tags:
  - app-library
  - decision
  - openloopd
  - overview
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RCYY6BX3MK74TZ0VGX7
    label: reads and writes
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1
    label: writes
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
    label: sends to
    direction: both
title: "App library: an app is a command line openloopd starts on the Mac"
created: 2026-11-24T06:14:52.529Z
updated: 2026-11-25T09:26:16.582Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RBH26H1JQPQD3SRAYSN -->

## What it decides

Apps and scripts registered with `openloopd`, which the headset lists and starts on the Mac: a wearer registers Kenbu once, then starts it from OpenLoop's menu in the headset. `openloopd` keeps the list, starts and stops the programs, makes their icons and serves both the headset and the control API. "It has no game logic of its own: an app is a command line" ([docs/ARCHITECTURE.md § App library](code:docs/ARCHITECTURE.md#L187-L192), [library.rs](code:apps/openloopd/src/library.rs#L1-L4)).

Everything runs on the library's own thread, the control API's threads and one reaper thread per running app; none is real-time and none is the link thread — the headset's requests arrive as `Event`s.

## Status

Tested against test instances and the fake headset only: no app has yet been started from the headset, nor brought to the front of a real session ([docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L766-L768)).

<!-- block 01M8632RCN5P4ZBAGWM943WGF0 -->

## What it looks like

![The desktop app's Library page against the mock openloopd: apps in the library with Running and In front badges, and an OpenXR app running outside it](media/01M8632RC41P74ADEBX1W7E5X9.png)

<!-- block 01M8636AV48CBA8BMJ3ZPM3P47 -->

## Related

- [Library messages: kinds 15–19, icons on the video lane](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S11N25M1CZT2H79F40K)
- [The render thread never sends: library requests go through a one-slot mailbox](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SACPM9SNX49133FAVPK)
- [Adding a running app reads it from the kernel and fills the form; nothing registers itself](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RGNCGJKP172Z47HNGTH)

<!-- block 01M890DFK136JKCT0BVK71HHS0 -->

## What it talks to

- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for the library requests; the app library ([control.rs\:29](code:apps/openloopd/src/control.rs#L29), [daemon.rs\:19](code:apps/openloopd/src/daemon.rs#L19), [main.rs\:70](code:apps/openloopd/src/main.rs#L70))
- reads and writes [apps.json](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RCYY6BX3MK74TZ0VGX7) for the registered apps ([library.rs\:345](code:apps/openloopd/src/library.rs#L345), [library.rs\:422](code:apps/openloopd/src/library.rs#L422))
- writes [Runtime manifest (openloop\_runtime.json)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1) for the manifest each launched app gets as XR_RUNTIME_JSON ([launch.rs\:17](code:apps/openloopd/src/launch.rs#L17), [launch.rs\:153-158](code:apps/openloopd/src/launch.rs#L153-L158))
- uses [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for app notices to the headset ([library.rs\:16](code:apps/openloopd/src/library.rs#L16), [library.rs\:736](code:apps/openloopd/src/library.rs#L736))
- sends to [Quest in-headset menu](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7) for the Library and app icons ([library.rs\:304](code:apps/openloopd/src/library.rs#L304), [library.rs\:314](code:apps/openloopd/src/library.rs#L314))
- receives from [Quest in-headset menu](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7) for LaunchApp and StopApp ([library.rs\:139-140](code:apps/quest/src/library.rs#L139-L140), [headset.rs\:417-418](code:packages/rust/stream/src/headset.rs#L417-L418))
