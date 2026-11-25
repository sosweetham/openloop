---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863MEND4ZVZTHWJGV3Q8M3C
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
address: 1g8d
tags:
  - audio
  - decision
  - playout
  - quest
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH
    label: constrains
    direction: to
title: "The headset plays sound through a small AAudio binding, not ndk::audio"
created: 2026-11-24T06:24:32.429Z
updated: 2026-11-25T09:26:20.850Z
appearance:
  preview: 01M8632SCFFN40T8XZEN55XPXZ
---

<!-- block 01M863MENF2W9JJHCQN7EQJDGP -->

## What it decides

The Quest client opens its AAudio output stream through its own small binding over `ndk-sys` ([aaudio.rs](code:apps/quest/src/aaudio.rs)), used by the client's player ([audio.rs](code:apps/quest/src/audio.rs)). Its AAudio callback plays what is due at the instant AAudio says its next frame will be heard ([docs/ARCHITECTURE.md § Audio](code:docs/ARCHITECTURE.md#L452-L456)).

<!-- block 01M863MENG4VN9FHD6C7W0X4HJ -->

## Why

"`ndk::audio` 0.9 is not used: its `Drop` panics when `AAudioStream_close` fails, and it reports the size `AAudioStream_setBufferSizeInFrames` granted, a success, as an error" ([aaudio.rs header](code:apps/quest/src/aaudio.rs#L1-L3)). The same kind of reason has the passthrough call `XR_FB_passthrough` directly rather than through openxr-rs's wrapper ([passthrough](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S7V8K80HEXEM43Z4AVM)).
