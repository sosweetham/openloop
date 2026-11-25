---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RXBMKN37ECWR68HEXBH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RT57XEXT667T3BYWR5F
address: 1e2d
tags:
  - decision
  - stream
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: constrains
    direction: to
title: "Encoder: HEVC 150 Mbps, RealTime off, a warm-up frame, spatial AQ and low-latency rate control off"
created: 2026-11-24T06:14:53.099Z
updated: 2026-11-25T09:26:19.648Z
appearance:
  preview: 01M8632RTG16T2J7HKGKF3TDSX
---

<!-- block 01M8632RXBWXC2PBJJHBTGAYAC -->

## What it decides

HEVC Main at [USB\_BITRATE](code:packages/rust/stream/src/video.rs#USB_BITRATE) 150 Mbps (the decoder is rated to 160), no frame reordering, speed over quality, keyframes only on demand, Annex-B with parameter sets on every keyframe ([encoder.rs](code:packages/rust/stream/src/encoder.rs#L1-L4)). Each setting below was measured ([docs/ARCHITECTURE.md § Encoder](code:docs/ARCHITECTURE.md#L657-L668))\:

- **`RealTime`**** off** ([encoder.rs](code:packages/rust/stream/src/encoder.rs#L135)): with it on, VideoToolbox slows itself to the frame rate after about 3 s — 15.0–15.5 ms p50 before, 8.8–8.9 ms after.
- **A blank warm-up frame** starts every session and is dropped: a session's first frame took 70 ms and queued the next ten past the compositor's six slots, so streams lost frames as they started.
- **Spatial adaptive QP off**: it moves bits from detail to flat areas; off, text and edges keep them (+1.2 dB at 150 Mbps).
- **Low-latency rate control off**: it caps HEVC near 100 Mbps at these sizes and takes about 22 ms a frame when paced.

USB bitrate is never reduced ([quality gates](code:docs/ROADMAP.md#L40)).

<!-- block 01M8636AV6H411BCAP8KXWM7TN -->

## Related

- [The headset shows the session begun last, and every stream opens with a ServerHello and a keyframe](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM)
- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)
