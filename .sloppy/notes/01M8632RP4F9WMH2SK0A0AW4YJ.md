---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RP4F9WMH2SK0A0AW4YJ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10e
tags:
  - decision
  - format
  - telemetry
  - time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: specified by
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
title: latency.json tells rhythm games how far a pose lags what the player sees
created: 2026-11-24T06:14:52.868Z
updated: 2026-11-25T09:26:19.226Z
appearance:
  preview: 01M8632QV5VQ5FRFBM5X5YYRN3
---

<!-- block 01M8632RP54Q1YPBZR5KG226SC -->

## What it decides

Poses for a display time are extrapolated from the newest tracking sample, and "an app that judges the player's motion against what was on screen (a rhythm game's hits) needs to know how far". While a session runs in front with tracking arriving, the telemetry thread — never a real-time one — rewrites `latency.json` in the state folder once a second through a `.partial` rename and removes it when that stops ([latency.rs](code:apps/openloopd/src/telemetry/latency.rs), [docs/ARCHITECTURE.md § Latency file](code:docs/ARCHITECTURE.md#L415-L427))\:

```json
{"format": "openloop-latency", "version": 1, "updated_unix_ms", "display_latency_ms",
 "lateness_ms", "sample_age_ms", "pose_lag_ms"}
```

`pose_lag_ms` is the display latency plus lateness plus sample age, never negative ([pose\_lag\_ns](code:packages/rust/stream/src/latency.rs#pose_lag_ns)); measured about 56 ms on a Quest 3. `OPENLOOP_LATENCY` moves it.

## How apps use it

As a hint: check `updated_unix_ms` is recent and treat a missing file as no streaming. "It is no part of OpenXR." Kenbu, the Godot rhythm game developed alongside OpenLoop, is the app it was written for ([README](code:README.md#L146)).

<!-- block 01M8636AV5AFMV2C305M60GYHP -->

## Related

- [Display latency is learnt from the headset: half its lateness, within 10 to 150 ms](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RS63D24K5N3PKZRNQ26)

<!-- block 01M890DFK33R4TMJ243JFCX9J5 -->

## What it talks to

- written by [openloopd telemetry](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS) for latency.json, once a second while an app streams ([latency.rs\:113-118](code:apps/openloopd/src/telemetry/latency.rs#L113-L118), [main.rs\:371-372](code:apps/openloopd/src/main.rs#L371-L372))
- specified by [openloop-control (control API)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21) for its path ([lib.rs\:30](code:packages/rust/control/src/lib.rs#L30), [lib.rs\:615-620](code:packages/rust/control/src/lib.rs#L615-L620))
