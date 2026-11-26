---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RVT6NWP5PN7ZZB6R9W0
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RT57XEXT667T3BYWR5F
address: 1e2b
tags:
  - decision
  - known-issue
  - stream
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5
    label: constrains
    direction: to
title: The encoded eye is the largest that keeps p95 encode inside one frame period
created: 2026-11-24T06:14:53.050Z
updated: 2026-11-25T09:26:19.532Z
appearance:
  preview: 01M8632RTG16T2J7HKGKF3TDSX
---

<!-- block 01M8632RVT54ETQ1K32ZMT0RHH -->

[packages/rust/stream/src/video.rs#encode\_eye](code:packages/rust/stream/src/video.rs#encode_eye)

<!-- block 01M8632RVV8NCHB8PNHPF6QDJM -->

## What it decides

Each eye is encoded at the app's size or at the largest size of the same aspect, in multiples of 16, that keeps VideoToolbox's p95 encode time inside one frame period: [ENCODE\_PIXEL\_RATE](code:packages/rust/stream/src/video.rs#ENCODE_PIXEL_RATE), 600 Mpx/s for both eyes, divided by the refresh rate ([encode\_eye](code:packages/rust/stream/src/video.rs#encode_eye)). At 90 Hz that is 1776x1856 per eye, a 3552x1856 stream ([docs/ARCHITECTURE.md § Encoded size](code:docs/ARCHITECTURE.md#L632-L646)).

## Why that size

Text is limited by this size, gameplay barely (the table runs 1680x1760 at 32.4 dB menu text to 2016x2112 at 34.4 dB, with p95 encode from 9.0–9.4 to 12.5 ms). The Quest 3's decoder is rated for 7.78 M 16x16 blocks a second; 3552x1856 at 90 Hz needs 2.3 M.

## Open

The pixel rate was measured on one M3 Max's media engine, "so results from other media engines matter most" ([README § Help wanted](code:README.md#L167-L169)).

<!-- block 01M8636AV5BQHSEDCNGTMV603K -->

## Related

- [Tested on one Mac and one Quest 3: other hardware is the open question](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T2WDRR1VDCDXV365K2R)
- [Encode-latency gate: p95 under one frame period, no frame dropped before encode](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RY8QD6HB84SZ46PZTRB)
