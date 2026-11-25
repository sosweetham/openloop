---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QMKE9AR1FJQ478RFY9N
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QM5GMEB83Z48NKKDXEF
address: 1a1
tags:
  - invariant
  - real-time
  - rules
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: constrains
    direction: to
title: "A real-time thread never allocates, locks or blocks"
created: 2026-11-24T06:14:51.795Z
updated: 2026-11-25T09:26:17.514Z
appearance:
  preview: 01M8632QMV4S0XYM267QQM488C
---

<!-- block 01M8632QMM8N78ZS9X5KTEC0FQ -->

[AI.md#L61-L76](code:AI.md#L61-L76)

<!-- block 01M8632QMMTA4HCZWA83E3M7X9 -->

## The rule

Frame pacing, pose handling, compositor submission and packet send/receive run on real-time threads, and **a real-time thread never allocates, locks or blocks**: pre-allocate at session start; hand data between threads through fixed-capacity lock-free rings or atomics, never `Mutex`, allocating channels or `Arc` clones in the hot loop; no logging formatters, `String` building or sleeping syscalls; mark the threads real-time (Mach time-constraint policy or an `os_workgroup`) with a budget derived from the headset's refresh rate, never hard-coded ([AI.md § Real-Time Paths](code:AI.md#L61-L76)).

<!-- block 01M8632QMNVMKMFMY1A0K53E0T -->

## Why

"A missed deadline here is a dropped frame in somebody's face" ([AI.md § Real-Time Paths](code:AI.md#L61-L65)).

<!-- block 01M8632QMNXZ57MWDS7PAQSJWR -->

## Where it is enforced

- Allocation-free hot paths are tested: [stream/tests/no\_alloc.rs](code:packages/rust/stream/tests/no_alloc.rs) and [playout/tests/no\_alloc.rs](code:packages/rust/playout/tests/no_alloc.rs).
- Telemetry on hot paths only bumps relaxed atomics ([telemetry/mod.rs](code:apps/openloopd/src/telemetry/mod.rs)).
- The audio IOProc only copies ([ioproc.rs](code:packages/rust/audiotap/src/ioproc.rs)).

## Where it does not hold yet

No thread is marked real-time yet; that is R2 stage S5 ([docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L769-L773)). The Quest client's render thread still sends under the link's writer lock (see the known issue under the Quest client).

<!-- block 01M8636AV2TWFG5G7Y5TD89W9W -->

## Related

- [Wait-free multi-slot records, not a seqlock or a triple buffer](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR)
- [Frames, haptics and encoded video cross in fixed-capacity SPSC rings](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP)
- [Telemetry: hot paths only bump relaxed atomics; one thread samples](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS)
- [Every HAL call runs on one non-real-time thread; the IOProc only copies](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R5TDF7741QN4ASXW6TS)
- [Known issue: the render thread sends under the link's writer lock](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S6XY5S7SZFCAT62H1W6)
- [The render thread never sends: library requests go through a one-slot mailbox](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SACPM9SNX49133FAVPK)
- [The playout ring evicts its oldest slot, so a late reader resumes with the newest audio](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SCXG5HW0E0AHKTY4VBV)
