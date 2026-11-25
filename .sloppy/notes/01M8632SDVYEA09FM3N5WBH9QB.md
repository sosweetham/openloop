---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SDVYEA09FM3N5WBH9QB
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
address: 1g8b
tags:
  - decision
  - playout
  - time
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X
    label: constrains
    direction: to
title: Output timestamps are trusted only once two agree
created: 2026-11-24T06:14:53.627Z
updated: 2026-11-25T09:26:20.057Z
appearance:
  preview: 01M8632SCFFN40T8XZEN55XPXZ
---

<!-- block 01M8632SDV851K55D4RGB1QW1Y -->

## What it decides

When the output will play the next frame written to it: presentation timestamps are trusted only once two agree, a lone outlier is ignored, and a lasting step is followed once a second timestamp confirms it. Without usable timestamps, the callback's own start time plus an estimated latency stands in ([clock.rs](code:packages/rust/playout/src/clock.rs#L1-L4)).

This is the playout's side of "AAudio plays the sound at the time it is due" ([README § How it works](code:README.md#L615-L617)).
