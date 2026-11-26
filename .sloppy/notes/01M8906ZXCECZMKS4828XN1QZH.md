---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RT57XEXT667T3BYWR5F
address: 1e2g
tags:
  - stream
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP
    label: feeds
    direction: to
title: "The VideoToolbox encoder: latency first, keyframes on demand"
created: 2026-11-25T09:22:28.909Z
updated: 2026-11-25T09:26:01.568Z
appearance:
  preview: 01M8632RTG16T2J7HKGKF3TDSX
---

<!-- block 01M890DFJYQKDG748WC0TE6397 -->

[packages/rust/stream/src/encoder.rs](code:packages/rust/stream/src/encoder.rs)

<!-- block 01M8906ZXEZV48298JHKP8GDXM -->

## What it is

VideoToolbox encoding configured for latency first: no frame reordering, speed over quality, keyframes only on demand ([encoder.rs header](code:packages/rust/stream/src/encoder.rs#L1-L4)). Output is Annex-B with parameter sets on every keyframe, so the headset can join or recover at any keyframe. HEVC or H.264, chosen by `Codec`, with the bitrate and low-latency rate control in `EncoderConfig` ([Codec](code:packages/rust/stream/src/encoder.rs#L38), [EncoderConfig](code:packages/rust/stream/src/encoder.rs#L61)).

<!-- block 01M890DFK0KS3ZS67E3QACNC68 -->

## What it talks to

- used by [openloop-runtime](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT) for encoding on the in-process path ([frame.rs:16](code:packages/rust/runtime/src/frame.rs#L16))
