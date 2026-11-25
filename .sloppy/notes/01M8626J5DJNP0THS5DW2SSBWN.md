---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1e
tags:
  - overview
  - stream
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
    label: sends to
    direction: both
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5
    label: part of
    direction: from
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: part of
    direction: from
title: "openloop-stream: the headset-facing half — link, clock, compositor, encoder"
created: 2026-11-24T05:59:28.685Z
updated: 2026-11-25T09:27:17.677Z
appearance:
  mark_radius: large
  preview: 01M8632RR3XCRD01MGNV1GRN70
---

<!-- block 01M8626J5D2TM3NFJ9CVF07S1T -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8632RQHYPD40B63YH2F1FBH -->

## What it is

The headset-facing half of OpenLoop: transports, tracking, composition and encoding ([lib.rs](code:packages/rust/stream/src/lib.rs)). `openloopd` runs the link; the app's process still composites and encodes until R2 S3, when both move into `openloopd` and the runtime drops VideoToolbox ([docs/ROADMAP.md § R2 stages](code:docs/ROADMAP.md#L25)).

The frame path today: the app renders → [compositor.rs](code:packages/rust/stream/src/compositor.rs) filters both eyes into one side-by-side 4\:2\:0 frame → [encoder.rs](code:packages/rust/stream/src/encoder.rs) encodes HEVC → the session's ring → `openloopd` → [link.rs](code:packages/rust/stream/src/link.rs) → the Quest, which decodes and submits each frame with the pose it was rendered for.

**The headset does lens distortion and reprojection**: OpenLoop composites layers, encodes and tags every frame with its render pose; the Quest's own compositor does the rest ([docs/ARCHITECTURE.md § Processes](code:docs/ARCHITECTURE.md#L47-L49)).

<!-- block 01M8626J5EVDY0ENGK8BJF3B6M -->

## The folder

[packages/rust/stream](code:packages/rust/stream)

<!-- block 01M8626J5ETZGQM3CT6GWT7ZMN -->

## Start here

- [src/lib.rs](code:packages/rust/stream/src/lib.rs)
- [Cargo.toml](code:packages/rust/stream/Cargo.toml)

<!-- block 01M890DFK0XK6PPPXNE84X0GHH -->

## What it talks to

- used by [openloop-runtime](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT) for pose prediction and the video settings ([Cargo.toml\:20](code:packages/rust/runtime/Cargo.toml#L20), [session.rs\:16](code:packages/rust/runtime/src/session.rs#L16))
- uses [openloop-protocol (stream protocol)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR) for the wire messages its link sends and receives ([Cargo.toml\:11](code:packages/rust/stream/Cargo.toml#L11), [link.rs\:16](code:packages/rust/stream/src/link.rs#L16))
- uses [openloop-ipc (runtime <-> openloopd)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E) for the HeadsetInfo and TrackingSample records it publishes ([Cargo.toml\:23](code:packages/rust/stream/Cargo.toml#L23), [shared.rs\:5](code:packages/rust/stream/src/shared.rs#L5))
- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for the headset link and its transports; the headset state the link publishes ([Cargo.toml\:19](code:apps/openloopd/Cargo.toml#L19), [main.rs\:62-63](code:apps/openloopd/src/main.rs#L62-L63), [control.rs\:24](code:apps/openloopd/src/control.rs#L24))
- used by [openloop-e2e](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR) for the pipeline latency and video settings a run is judged against ([Cargo.toml\:13](code:packages/rust/e2e/Cargo.toml#L13), [report.rs\:7](code:packages/rust/e2e/src/report.rs#L7))
- used by [openloopd stage](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3) for sending video and sound to the headset ([stage.rs\:14](code:apps/openloopd/src/stage.rs#L14), [stage.rs\:176](code:apps/openloopd/src/stage.rs#L176))
- used by [openloopd app library](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR) for app notices to the headset ([library.rs\:16](code:apps/openloopd/src/library.rs#L16), [library.rs\:736](code:apps/openloopd/src/library.rs#L736))
- used by [openloopd telemetry](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS) for pose lag and the link's stats ([latency.rs\:9](code:apps/openloopd/src/telemetry/latency.rs#L9), [sample.rs\:13](code:apps/openloopd/src/telemetry/sample.rs#L13))
- uses [Stream link and transports](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1) for its connection and transports ([headset.rs\:13](code:packages/rust/stream/src/headset.rs#L13))
- sends to [Quest client](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57) for ServerHello, video frames and haptics ([headset.rs\:268](code:packages/rust/stream/src/headset.rs#L268), [headset.rs\:420](code:packages/rust/stream/src/headset.rs#L420))
- receives from [Quest client](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57) for ClientHello and clock pongs ([net.rs\:268](code:apps/quest/src/net.rs#L268), [net.rs\:340](code:apps/quest/src/net.rs#L340))
- receives from [Quest headset loop](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD) for tracking, keyframe requests and input focus ([headset.rs\:834](code:apps/quest/src/headset.rs#L834), [headset.rs\:537](code:apps/quest/src/headset.rs#L537))
- receives from [openloop-fake-headset](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ) for playing the headset in tests ([headset.rs\:6](code:packages/rust/fake-headset/src/headset.rs#L6), [video.rs\:5](code:packages/rust/fake-headset/src/video.rs#L5))
