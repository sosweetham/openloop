---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c3
tags:
  - decision
  - ipc
  - real-time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T
    label: feeds
    direction: to
title: "Frames, haptics and encoded video cross in fixed-capacity SPSC rings"
created: 2026-11-24T06:14:52.054Z
updated: 2026-11-25T09:26:17.885Z
appearance:
  preview: 01M8632QVPB8HHNW8QA5S2SQAP
---

<!-- block 01M8632QWPJ1K8NFEMPKC9R82H -->

## What it decides

Frame submissions, haptics and — until S3 — encoded video go through fixed-capacity single-producer, single-consumer rings ([ring.rs](code:packages/rust/ipc/src/ring.rs#SpscRing), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L74-L75)). Encoded access units use [access\_unit.rs](code:packages/rust/ipc/src/access_unit.rs), sized in the region's layout (`AU_SLOTS`, `AU_SLOT_BYTES` in [region.rs](code:packages/rust/ipc/src/region.rs#AU_SLOTS)); the layout is versioned by `LAYOUT_FINGERPRINT`.

## Why

It is the hand-off the real-time rule asks for: fixed capacity, no allocation, no lock. The video ring exists only while the app still encodes (R2 S1/S2); S3 moves encoding into `openloopd` ([access\_unit.rs](code:packages/rust/ipc/src/access_unit.rs#L1-L2)).
