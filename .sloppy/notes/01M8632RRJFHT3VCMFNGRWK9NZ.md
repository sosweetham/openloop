---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RRJFHT3VCMFNGRWK9NZ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
address: 1e1
tags:
  - invariant
  - stream
  - time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
    label: constrains
    direction: to
title: "One clock: every time the app sees is XrTime on the Mac's CLOCK_UPTIME_RAW"
created: 2026-11-24T06:14:52.946Z
updated: 2026-11-25T09:26:19.391Z
appearance:
  preview: 01M8632QV5VQ5FRFBM5X5YYRN3
---

<!-- block 01M8632RRJC6ASYKFDBK24BDR2 -->

## The invariant

`XrTime` is nanoseconds in the Mac's monotonic clock (`CLOCK_UPTIME_RAW`). Mac-initiated pings map it to the headset's clock, keeping the fastest round trip; "the mapping lives in one place, and every time the app sees is in the Mac domain" ([ClockSync](code:packages/rust/stream/src/time.rs#ClockSync), [docs/ARCHITECTURE.md § Time](code:docs/ARCHITECTURE.md#L394-L398)). Anything in the headset's clock domain carries that in its type ([AI.md](code:AI.md#L75-L76)).

Core Audio's host time is converted the same way: `CLOCK_UPTIME_RAW` "is identical to the result of mach_absolute_time() after the appropriate mach\_timebase conversion" ([audiotap time.rs](code:packages/rust/audiotap/src/time.rs)).

## Why

A frame's predicted display time and its sound are both set ahead on the same clock, so they line up ([README § How it works](code:README.md#L618-L619)). The fake headset runs its own clock with an offset and a drift "so the Mac's clock mapping has real work to do" ([fake-headset clock.rs](code:packages/rust/fake-headset/src/clock.rs)).

<!-- block 01M8636AV5HV07FCXMV8QM12EF -->

## Related

- [Sound is due a fixed 40 ms after capture; only video follows the learnt latency](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R7XY4TCW9KVB9QNNQED)
