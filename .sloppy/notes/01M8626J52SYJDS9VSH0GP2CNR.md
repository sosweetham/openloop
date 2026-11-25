---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1i
tags:
  - overview
  - test-gate
  - testing
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN
    label: reads
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R6W0P6QJWN409R9GQQZ
    label: reads
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: uses
    direction: to
title: "Testing: cargo test never touches a headset; e2e runs hello_xr against a fake one"
created: 2026-11-24T05:59:28.674Z
updated: 2026-11-25T09:34:15.387Z
appearance:
  mark_radius: large
  preview: 01M8632RYP5M5SVHMM5QSFP8K0
---

<!-- block 01M8626J52MJ9SBY92NV8HYG6F -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8632STJT2DE4J5T07YRCFD5 -->

## What it decides

`cargo test` never touches a headset: the runtime's unit tests run without a listener, link tests bind ephemeral loopback ports, USB-networking tests bind `::1` and `fe80::1%lo0` from a scripted interface finder ([stream/tests/routes.rs](code:packages/rust/stream/tests/routes.rs)) ([docs/ARCHITECTURE.md § Testing](code:docs/ARCHITECTURE.md#L699-L718)).

[scripts/e2e.sh](code:scripts/e2e.sh) runs Khronos's `hello_xr` on this checkout's runtime while `openloop-fake-headset` stands in on a port the kernel picks ([e2e main.rs](code:packages/rust/e2e/src/main.rs)), in two modes: **in-process** (10 s) and **openloopd**, under a throwaway launchd label, where one `hello_xr` is killed mid-stream and a second takes over the same link ([harness.rs](code:packages/rust/e2e/src/harness.rs)).

## What fails a run

Unless a stream of the size `openloop_stream::video` sets starts, video arrives at the headset's refresh rate, every stream starts with a keyframe, frame indices have no gaps, the fake headset finds no protocol errors and `hello_xr` quits cleanly. In openloopd mode also unless `openloopd` keeps its process and the one link across the crash, ends the dead stream with `StreamEnded`, writes a report per session, and the sound arrives as the tone it was, due about the pipeline latency after capture ([report.rs](code:packages/rust/e2e/src/report.rs), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L719-L737)).

Neither touches adb, port 47800, the installed `openloopd`, Core Audio, a running app or any interface but loopback.

<!-- block 01M8626J522FS2ZQTAXQ3J207R -->

## The folder

[packages/rust/e2e](code:packages/rust/e2e)

<!-- block 01M8626J539Q8MSM1AF66H532K -->

## Start here

- [src/main.rs](code:packages/rust/e2e/src/main.rs)
- [Cargo.toml](code:packages/rust/e2e/Cargo.toml)

<!-- block 01M8636AV7X2F7A2616ACHEJBS -->

## Related

- [The fake headset reproduces stalls, keyframe requests and clock drift](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ)
- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)
- [Off port 47800, openloopd leaves adb, USB networking and the I/O Registry alone](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0HJRSB9QK1Q8BFK96Y)

<!-- block 01M890DFK1V6Q4TJ42V87F2ND8 -->

## What it talks to

- uses [openloop-audiotap](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY) for the test tone it listens for ([Cargo.toml\:12](code:packages/rust/e2e/Cargo.toml#L12), [report.rs\:221](code:packages/rust/e2e/src/report.rs#L221))
- uses [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for the pipeline latency and video settings a run is judged against ([Cargo.toml\:13](code:packages/rust/e2e/Cargo.toml#L13), [report.rs\:7](code:packages/rust/e2e/src/report.rs#L7))
- uses [openloop-fake-headset](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ) for standing in for the Quest ([main.rs\:2](code:packages/rust/e2e/src/main.rs#L2), [e2e.sh\:47](code:scripts/e2e.sh#L47))
- uses [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for running hello\_xr against an instance under a launchd label of its own ([harness.rs\:46](code:packages/rust/e2e/src/harness.rs#L46), [harness.rs\:90-91](code:packages/rust/e2e/src/harness.rs#L90-L91))
- used by [Scripts](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB) for scripts/e2e.sh ([e2e.sh\:43](code:scripts/e2e.sh#L43), [e2e.sh\:45](code:scripts/e2e.sh#L45))
- reads [Session reports (sessions/\*.json)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN) for judging the run ([main.rs\:245](code:packages/rust/e2e/src/main.rs#L245), [main.rs\:289](code:packages/rust/e2e/src/main.rs#L289))
- reads [openloopd.log](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R6W0P6QJWN409R9GQQZ) for openloopd's markers ([harness.rs\:69](code:packages/rust/e2e/src/harness.rs#L69), [harness.rs\:171](code:packages/rust/e2e/src/harness.rs#L171))
- uses [openloop-runtime](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT) for the runtime hello\_xr loads, named to the loader by a manifest in `XR_RUNTIME_JSON` so nothing is installed ([harness.rs\:36-42](code:packages/rust/e2e/src/harness.rs#L36-L42))
