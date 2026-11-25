---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R7XY4TCW9KVB9QNNQED
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
address: 1d7e
tags:
  - audio
  - decision
  - known-issue
  - time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
title: "Sound is due a fixed 40 ms after capture; only video follows the learnt latency"
created: 2026-11-24T06:14:52.413Z
updated: 2026-11-25T09:26:18.771Z
appearance:
  preview: 01M8632QV5VQ5FRFBM5X5YYRN3
---

<!-- block 01M8632R7XS4JQRWKBTFBKRN1P -->

[packages/rust/stream/src/headset.rs#PIPELINE\_LATENCY\_NS](code:packages/rust/stream/src/headset.rs#PIPELINE_LATENCY_NS)

<!-- block 01M8632R7YKC6APWBM4BDDVCA8 -->

## What it decides

Each 5 ms audio packet is to be heard `PIPELINE_LATENCY_NS` (40 ms, [headset.rs](code:packages/rust/stream/src/headset.rs#PIPELINE_LATENCY_NS)) after its capture, on the headset's clock. A video frame's display time is the session's display latency after its deadline, which starts at the same figure and follows what the headset measures ([docs/ARCHITECTURE.md § Audio](code:docs/ARCHITECTURE.md#L441-L446)).

## Why audio stays fixed

"A moving audio delay would be heard" ([docs/ARCHITECTURE.md § Display latency](code:docs/ARCHITECTURE.md#L411-L412)).

## Consequence

When frames take longer than 40 ms to reach the eye — measured on a Quest 3 the record settles near 64 ms — the picture trails the sound by the difference. The R2 audio gate asks that any A/V offset OpenLoop adds be reported ([docs/ROADMAP.md](code:docs/ROADMAP.md#L44)).

<!-- block 01M8636AV4WXGGEPFBJBNGY7XZ -->

## Related

- [Display latency is learnt from the headset: half its lateness, within 10 to 150 ms](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RS63D24K5N3PKZRNQ26)
- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)
