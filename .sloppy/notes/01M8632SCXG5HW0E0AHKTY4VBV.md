---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SCXG5HW0E0AHKTY4VBV
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
address: 1g8a
tags:
  - decision
  - playout
  - real-time
  - testing
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
    label: constrains
    direction: to
title: "The playout ring evicts its oldest slot, so a late reader resumes with the newest audio"
created: 2026-11-24T06:14:53.597Z
updated: 2026-11-25T09:26:20.039Z
appearance:
  preview: 01M8632SCFFN40T8XZEN55XPXZ
---

<!-- block 01M8632SCYYTX3Q5NYD0T6F1EH -->

## What it decides

A fixed ring of reusable slots from one producer (the network thread, [packet.rs](code:packages/rust/playout/src/packet.rs)) to one consumer (the audio callback). Both ends are wait-free and never allocate after construction; "a full ring makes room by evicting its oldest slot, so a consumer that fell behind resumes with the newest data rather than the stalest". Slots carry Vyukov-style sequence numbers, and consumer and evicting producer both take slots by compare-and-swap on `tail`, so exactly one owns any published slot ([ring.rs](code:packages/rust/playout/src/ring.rs#L1-L8)).

## How it is proven

The atomics are swapped for loom's under `--cfg loom` so the model checker explores every interleaving ([sync.rs](code:packages/rust/playout/src/sync.rs)); [tests/no\_alloc.rs](code:packages/rust/playout/tests/no_alloc.rs) checks the callback never allocates, and [tests/sim.rs](code:packages/rust/playout/tests/sim.rs) simulates clocks and drift.

The output's buffer size is changed only by the thread that owns it, from its underrun count — never from the data callback ([tuner.rs](code:packages/rust/playout/src/tuner.rs)).
