---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g9
tags:
  - quest
  - video
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: sends to
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
    label: receives from
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
    label: uses
    direction: to
title: "The Quest's OpenXR loop: session, tracking upload and each frame presented with its pose"
created: 2026-11-25T09:22:28.955Z
updated: 2026-11-25T09:26:16.901Z
appearance:
  preview: 01M8632S39N8JP4WN999TMP3HF
---

<!-- block 01M890DFJYVFSRJ0623Q74BPKX -->

[apps/quest/src/headset.rs](code:apps/quest/src/headset.rs)

<!-- block 01M8906ZYW2NGX83KPP7F9N14V -->

## What it is

The headset side of OpenXR: session lifecycle, tracking and input upload, and presenting each decoded frame with the pose it was rendered for so the compositor reprojects it ([headset.rs header](code:apps/quest/src/headset.rs#L1-L2)). Rendering, decoding and the video plane are [render.rs](code:apps/quest/src/render.rs), [decoder.rs](code:apps/quest/src/decoder.rs) and [video.rs](code:apps/quest/src/video.rs); the composition-layer filtering the stream and the menu ask for is set here ([Filters](code:apps/quest/src/headset.rs#L42-L45)).

<!-- block 01M890DFK3DDZE9AXX8ZSQ0EMF -->

## What it talks to

- sends to [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for tracking, keyframe requests and input focus ([headset.rs\:834](code:apps/quest/src/headset.rs#L834), [headset.rs\:537](code:apps/quest/src/headset.rs#L537))
- receives from [Quest client](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57) for the link's events ([headset.rs\:20](code:apps/quest/src/headset.rs#L20))
- uses [Quest audio](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH) for the AAudio output ([headset.rs\:16](code:apps/quest/src/headset.rs#L16))
- uses [Quest in-headset menu](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7) for the in-headset menu ([headset.rs\:19](code:apps/quest/src/headset.rs#L19))
