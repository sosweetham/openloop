---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RM3JTW121FR5CVN8SAN
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10b
tags:
  - decision
  - format
  - telemetry
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R01376NMZCS928QYCR8
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: specified by
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R01376NMZCS928QYCR8
    label: capped by
    direction: to
title: The telemetry cache is binary OLT1 rows in appended gzip members
created: 2026-11-24T06:14:52.803Z
updated: 2026-11-25T09:26:21.138Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RM4Z1D0AXP0J956N6E5 -->

## The format

`<first row's Unix ms>.olt.gz` under `~/Library/Caches/OpenLoop/telemetry` (`OPENLOOP_TELEMETRY` moves it). Every 5 s the rows since are appended as one gzip member; decompressed: `OLT1`, a catalog (each track's id and its series ids), then rows of `u8` track index, `u64` sequence, `u64` Unix ms and an `f32` per series, little-endian ([chunk.rs](code:apps/openloopd/src/telemetry/chunk.rs#L1-L12)). A chunk closes after 10 minutes or an eighth of the cap; the oldest go first to stay under `telemetry_cache_mb` (default 200; 0 keeps nothing on disk).

## Why binary, and why gzip members

"A JSON row of 64 pose floats at 30 Hz is several times the size and the time to write"; gzip members keep `gunzip -c` working "and lose only the member being written if `openloopd` dies". A reader maps series by id, so chunks from other builds still read ([docs/ARCHITECTURE.md § Cache on disk](code:docs/ARCHITECTURE.md#L362-L377)).

## Measured

About 10 KB/s raw and 4.6 KB/s on disk with the fake headset streaming, so the default cap holds about 12 hours of streaming. The sampler never waits for the disk: while an export holds it, rows wait in memory up to a minute's worth.

<!-- block 01M890DFK2PHAJMRRS7PAT0HX2 -->

## What it talks to

- read and written by [openloopd telemetry](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS) for the on-disk cache ([chunk.rs\:27](code:apps/openloopd/src/telemetry/chunk.rs#L27), [chunk.rs\:174-177](code:apps/openloopd/src/telemetry/chunk.rs#L174-L177))
- specified by [openloop-control (control API)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21) for its folder ([lib.rs\:28](code:packages/rust/control/src/lib.rs#L28), [lib.rs\:599](code:packages/rust/control/src/lib.rs#L599))
