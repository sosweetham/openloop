---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d10
tags:
  - invariant
  - openloopd
  - overview
  - real-time
  - telemetry
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RM3JTW121FR5CVN8SAN
    label: reads and writes
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RP4F9WMH2SK0A0AW4YJ
    label: writes
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN
    label: reads
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R6W0P6QJWN409R9GQQZ
    label: reads
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R01376NMZCS928QYCR8
    label: reads
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: constrains
    direction: to
title: "Telemetry: hot paths only bump relaxed atomics; one thread samples"
created: 2026-11-24T06:14:52.763Z
updated: 2026-11-25T09:26:19.108Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RJW0SHZ7B67NZHZFXHD -->

## What it decides

Everything traceable about the link, video, sound, tracking and headset, as named time series for the desktop app's charts, kept on disk and exported or dumped for bug reports ([telemetry/mod.rs](code:apps/openloopd/src/telemetry/mod.rs)). **Hot paths only bump relaxed atomics; nothing on them locks, allocates or formats for telemetry** — about three `Instant::now()` and ten atomic adds per message on a link ([docs/ARCHITECTURE.md § Telemetry](code:docs/ARCHITECTURE.md#L310-L316), [Traffic](code:packages/rust/stream/src/link.rs#Traffic)).

One thread, `openloopd-telemetry`, samples on an absolute 30 Hz grid into three tracks: `scalars` at 10 Hz, `poses` at 30 Hz while tracking is live, and `headset`, one row per `ClientStats` ([sample.rs](code:apps/openloopd/src/telemetry/sample.rs), [docs/ARCHITECTURE.md § Sampling](code:docs/ARCHITECTURE.md#L337-L351)). Rates are over the last second of samples.

## Status

Run against test instances and the fake headset only; the Quest client's `ClientStats` is unit-tested but not yet read from a headset ([docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L763-L765)).

<!-- block 01M8636AV5Q2RY4B4P1YDD0FZV -->

## Related

- [A real-time thread never allocates, locks or blocks](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QMKE9AR1FJQ478RFY9N)
- [The Telemetry page: Layer Cake charts polled four times a second while visible](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SN7C0XCPWEEPWKH4EH3)

<!-- block 01M890DFK1VVX6GT1STN3M3KCZ -->

## What it talks to

- used by [mock openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SJJDM1GBE787R99199T) for openloopd's own telemetry code, included by path ([telemetry.rs\:9-15](code:apps/openloop-app/src-tauri/examples/mock_openloopd/telemetry.rs#L9-L15))
- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for telemetry polls, exports and dumps; its counters ([control.rs\:33](code:apps/openloopd/src/control.rs#L33), [daemon.rs\:23](code:apps/openloopd/src/daemon.rs#L23), [main.rs\:75](code:apps/openloopd/src/main.rs#L75))
- used by [openloopd session](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T) for frame timings ([session.rs\:20](code:apps/openloopd/src/session.rs#L20))
- reads and writes [Telemetry cache (\*.olt.gz)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RM3JTW121FR5CVN8SAN) for the on-disk cache ([chunk.rs\:27](code:apps/openloopd/src/telemetry/chunk.rs#L27), [chunk.rs\:174-177](code:apps/openloopd/src/telemetry/chunk.rs#L174-L177))
- writes [latency.json](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RP4F9WMH2SK0A0AW4YJ) for latency.json, once a second while an app streams ([latency.rs\:113-118](code:apps/openloopd/src/telemetry/latency.rs#L113-L118), [main.rs\:371-372](code:apps/openloopd/src/main.rs#L371-L372))
- reads [Session reports (sessions/\*.json)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN) for the bug-report dump ([mod.rs\:376](code:apps/openloopd/src/telemetry/mod.rs#L376))
- reads [openloopd.log](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R6W0P6QJWN409R9GQQZ) for the bug-report dump ([mod.rs\:359](code:apps/openloopd/src/telemetry/mod.rs#L359))
- reads [settings.json](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R01376NMZCS928QYCR8) for the bug-report dump ([mod.rs\:353-354](code:apps/openloopd/src/telemetry/mod.rs#L353-L354))
- uses [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for pose lag and the link's stats ([latency.rs\:9](code:apps/openloopd/src/telemetry/latency.rs#L9), [sample.rs\:13](code:apps/openloopd/src/telemetry/sample.rs#L13))
