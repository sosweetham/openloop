---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4XKY084MSMJ3NQM17Q
address: 1j1
tags:
  - roadmap
  - test-gate
  - testing
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN
    label: judged on
    direction: to
title: "Quality gates: a streaming milestone is done when its session report passes, not when it looks right"
created: 2026-11-24T06:14:54.269Z
updated: 2026-11-24T06:16:17.039Z
appearance:
  preview: 01M8632T1CMM2M8SNVKZZ9K8Z3
---

<!-- block 01M8632T1Y9EBCTRWC1222RD94 -->

## The gates

([docs/ROADMAP.md § Quality gates](code:docs/ROADMAP.md#L30-L44))

- Keyframe requests over USB in a 5-minute session: 0 (R4).
- Frames dropped before encode, USB, 90 Hz, steady state: 0 (R4).
- Encode latency p95 under one frame period, target single-digit ms (R4).
- Frame-pacing stddev under 0.5 ms, no interval over 2× the period (R4).
- USB bitrate never reduced (R4).
- Meta-button recenter recentres; Godot receives `pose_recentered` (R4).
- Controller motion-to-photon measured and reported every session (R6).
- Encoded frames discarded by the client decoder: 0 (R4).
- Audio dropouts over USB in 5 minutes: 0; any A/V offset OpenLoop adds is reported (R2).

## Not yet measured

Frame pacing is not locked to the headset (S4), motion-to-photon is not measured, and the session report measures only frame loss and frame-to-encode time ([docs/ROADMAP.md](code:docs/ROADMAP.md#L8-L9)). The remaining gates come from a scripted session with the headset.

<!-- block 01M8636AV8NP8PM1HZFSQ39ER2 -->

## Related

- [One JSON report per app session is what the quality gates are judged on](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN)
- [Encode-latency gate: p95 under one frame period, no frame dropped before encode](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RY8QD6HB84SZ46PZTRB)
