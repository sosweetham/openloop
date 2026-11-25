---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M863KXZR4QEPJXB68F0AN02S
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
address: 1e3
tags:
  - real-time
  - stream
  - telemetry
  - test-gate
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN
    label: constrains
    direction: to
title: "Latency is recorded on the frame path into fixed atomic histograms: 0.1 ms bins up to 51.2 ms"
created: 2026-11-24T06:24:15.352Z
updated: 2026-11-25T09:26:20.811Z
appearance:
  preview: 01M8632RR3XCRD01MGNV1GRN70
---

<!-- block 01M863KXZS04649YWGQ9PEAQCJ -->

## What it decides

Latency distributions on the frame path are recorded "without allocating or locking, and read back off it" ([stats.rs](code:packages/rust/stream/src/stats.rs#L1-L2)): a `Histogram` is 512 relaxed-atomic bins of 0.1 ms up to 51.2 ms, the last holding everything slower, plus a count and a maximum; `record` is wait-free ([Histogram](code:packages/rust/stream/src/stats.rs#L6-L34)). A quantile is the upper edge of the bin holding it. `Window` keeps the count, mean and maximum since the last `take`, for telemetry sampled at a fixed rate.

<!-- block 01M863KXZT0VMTV0WTJRSW1MX3 -->

## Who reads it

The runtime's frame loop records compose and encode times into it ([frame.rs](code:packages/rust/runtime/src/frame.rs#L47-L49)), and `openloopd`'s session report records frame start to encoded ([report.rs](code:apps/openloopd/src/report.rs#L43)) — the p95 the encode-latency gate is judged on ([one JSON report per app session](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN)).

<!-- block 01M863KXZTMRXHAYFBM8RSSHA6 -->

## The rule it keeps

The frame path runs under the project's real-time rule, which forbids allocation, locks and string building there ([a real-time thread never allocates, locks or blocks](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QMKE9AR1FJQ478RFY9N)).
