---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RTYHCRDV79DN8KP41TV
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RT57XEXT667T3BYWR5F
address: 1e2a
tags:
  - decision
  - runtime
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RVT6NWP5PN7ZZB6R9W0
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
title: "Apps render each eye at 1.4 × the headset's size: supersampling antialiases"
created: 2026-11-24T06:14:53.022Z
updated: 2026-11-25T09:26:19.493Z
appearance:
  preview: 01M8632RTG16T2J7HKGKF3TDSX
---

<!-- block 01M8632RTZ0CFT7VR3XRDKJDQ4 -->

[packages/rust/stream/src/video.rs#DEFAULT\_RENDER\_SCALE](code:packages/rust/stream/src/video.rs#DEFAULT_RENDER_SCALE)

<!-- block 01M8632RV08VEZ7XAGATK9MWAA -->

## What it decides

`xrEnumerateViewConfigurationViews` recommends the headset's size times [DEFAULT\_RENDER\_SCALE](code:packages/rust/stream/src/video.rs#DEFAULT_RENDER_SCALE) (1.4), rounded to 16: 2352x2464 for a Quest 3. `OPENLOOP_RENDER_SCALE` (0.5 to 2.0) sets it per app process; an engine's own multiplier applies on top. An app rendering below the encoded size is encoded as it is, never scaled up ([docs/ARCHITECTURE.md § Render size](code:docs/ARCHITECTURE.md#L624-L630)).

## Why

"Supersampling antialiases whatever the app draws": Kenbu's gameplay goes from 27.3 to 29.7 dB at the same encoded size, for 1.3–1.7 ms more GPU time per frame.
