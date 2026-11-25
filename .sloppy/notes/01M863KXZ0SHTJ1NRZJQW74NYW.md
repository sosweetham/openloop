---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZ0SHTJ1NRZJQW74NYW
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
address: 1g8c
tags:
  - audio
  - invariant
  - playout
  - quest
  - real-time
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
    label: constrains
    direction: to
title: "Received audio is stored by frame, each slot keyed by its frame and schedule, so a reused slot reads as missing"
created: 2026-11-24T06:24:15.328Z
updated: 2026-11-25T09:26:20.732Z
appearance:
  preview: 01M8632SCFFN40T8XZEN55XPXZ
---

<!-- block 01M863KXZ1QRCT6999ZHB4J35E -->

## The invariant

Received audio waits in planar samples indexed by frame, with each frame's identity kept beside it — the schedule's epoch and the frame number in one `u64` key — "so a slot reused by a later frame or schedule reads as missing" ([store.rs](code:packages/rust/playout/src/store.rs#L1-L3), [Frames:\:has](code:packages/rust/playout/src/store.rs#L32-L34)). Beside the samples sit the schedule's anchors: each packet's first frame with its presentation time.

<!-- block 01M863KXZ26Q8N15JXZ7106YXC -->

## The sizes

`CAPACITY` is 65,536 frames, 1.37 s at 48 kHz, with 512 anchors; everything is allocated when the store is made, and the first `TAPS` frames are mirrored past the end so every interpolation window is contiguous ([store.rs](code:packages/rust/playout/src/store.rs#L8-L26)).
