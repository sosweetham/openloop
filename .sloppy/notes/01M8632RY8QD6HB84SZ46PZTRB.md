---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RY8QD6HB84SZ46PZTRB
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY
address: 1j1a
aliases:
  - 1e2e
tags:
  - test-gate
  - testing
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S
    label: measured by
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: tests
    direction: to
title: "Encode-latency gate: p95 under one frame period, no frame dropped before encode"
created: 2026-11-24T06:14:53.128Z
updated: 2026-11-25T09:26:21.177Z
appearance:
  preview: 01M8632RYP5M5SVHMM5QSFP8K0
---

<!-- block 01M8632RY88R2EE55QHH8NHCFY -->

## The gate

[encode\_latency.rs](code:packages/rust/stream/tests/encode_latency.rs) holds the encode-latency gate on this Mac's media engine, on demand: 20 s of a moving scene rendered at the default render scale, filtered down and encoded at the USB bitrate, with no frame dropped before encode ([docs/ROADMAP.md](code:docs/ROADMAP.md#L46-L49)).

```sh
cargo test -p openloop-stream --release --test encode_latency -- --ignored composed_frames
```

Limit: encode p95 under one frame period, target single-digit ms (R4) ([docs/ROADMAP.md § Quality gates](code:docs/ROADMAP.md#L34-L38)). It is ignored by default because it needs the real media engine.

<!-- block 01M8636AV6E1P85ABF69QNEH4V -->

## Related

- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)
