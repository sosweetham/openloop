---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1g
tags:
  - decision
  - overview
  - quest
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: uses
    direction: to
title: "The Quest client: pure Rust, decode and submit each frame with its render pose"
created: 2026-11-24T05:59:28.667Z
updated: 2026-11-25T09:34:15.367Z
appearance:
  mark_radius: large
  preview: 01M8632S39N8JP4WN999TMP3HF
---

<!-- block 01M8626J4WJ80WCVCNJMXM7VVB -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8634NTCHAKGJRV3X6M2Q7HT -->

## What it decides

The headset app (`openloop.quest`) is pure Rust plus an [AndroidManifest.xml](code:apps/quest/AndroidManifest.xml): `NativeActivity` via `android-activity`, OpenXR through the Khronos Android loader, `AMediaCodec` decoding into an `AImageReader` whose images GLES 3 samples through EGLImages, without copies ([lib.rs](code:apps/quest/src/lib.rs), [docs/ARCHITECTURE.md § Quest client](code:docs/ARCHITECTURE.md#L593-L611)). It submits each decoded frame with the pose it was rendered for, so the headset's compositor reprojects it ([headset.rs](code:apps/quest/src/headset.rs#L1-L2)).

## Why no Java

There are no Java or Kotlin sources: the few Java-only features (USB networking, multicast lock, system keyboard) are reached through JNI from Rust. Only `route`, `library`, `menu`, `pointer`, `stats` and `ui` build off Android, "so their tests run on the Mac" ([lib.rs](code:apps/quest/src/lib.rs#L1-L3)).

Its link to the Mac is [net.rs](code:apps/quest/src/net.rs): it keeps retrying, "so launch order does not matter".

<!-- block 01M8626J4W937GVT0N09HX5F7N -->

## The folder

[apps/quest](code:apps/quest)

<!-- block 01M8626J4XEHK4J2V1HVJWWGXK -->

## Start here

- [src/lib.rs](code:apps/quest/src/lib.rs)
- [Cargo.toml](code:apps/quest/Cargo.toml)

<!-- block 01M8636AV6WCVKTWPGHGPTWHTS -->

## Related

- [The headset picks the route: USB networking when it connects, adb as the fallback](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q)
- [The in-headset menu: hold the left menu button; Library and Settings pages](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7)
- [Playout: play each frame at its presentation time on the output's own clock](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X)

<!-- block 01M890DFK0CB3V7RZT7PV6S6R9 -->

## What it talks to

- uses [openloop-protocol (stream protocol)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR) for the wire messages ([Cargo.toml\:16](code:apps/quest/Cargo.toml#L16), [net.rs\:15](code:apps/quest/src/net.rs#L15))
- uses [openloop-playout](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X) for playing received sound at its presentation time; writing received audio into the playout ring ([Cargo.toml\:29](code:apps/quest/Cargo.toml#L29), [headset.rs\:357](code:apps/quest/src/headset.rs#L357), [net.rs\:14](code:apps/quest/src/net.rs#L14))
- receives from [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for ServerHello, video frames and haptics ([headset.rs\:268](code:packages/rust/stream/src/headset.rs#L268), [headset.rs\:420](code:packages/rust/stream/src/headset.rs#L420))
- sends to [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for ClientHello and clock pongs ([net.rs\:268](code:apps/quest/src/net.rs#L268), [net.rs\:340](code:apps/quest/src/net.rs#L340))
- used by [Quest headset loop](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD) for the link's events ([headset.rs\:20](code:apps/quest/src/headset.rs#L20))
- uses [Quest in-headset menu](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7) for the library shelf and its request mailbox ([net.rs\:22](code:apps/quest/src/net.rs#L22))
- uses [Stream link and transports](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1) for reaching the Mac on port 47800, over USB networking once it is up and otherwise through `adb reverse` ([net.rs\:1-3](code:apps/quest/src/net.rs#L1-L3), [net.rs\:17](code:apps/quest/src/net.rs#L17), [route.rs\:1-3](code:apps/quest/src/route.rs#L1-L3))
