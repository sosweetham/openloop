---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZNXZ9AQT13CA1QYYKN
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d3
tags:
  - format
  - openloopd
  - test-gate
  - testing
title: One JSON report per app session is what the quality gates are judged on
created: 2026-11-24T06:14:52.149Z
updated: 2026-11-25T09:26:01.570Z
appearance:
  preview: 01M8632QYJFM9NV4YH0MNXE2XP
---

<!-- block 01M8632QZNT8GSK8GDRPJ74PRC -->

## What it decides

When a session goes, `openloopd` writes one JSON report to `~/Library/Logs/OpenLoop/sessions/` ([report.rs](code:apps/openloopd/src/report.rs)), including frames that never reached it, the time from each frame's start to its encoded access unit, and what became of its sound ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L690-L692), [§ Today](code:docs/ARCHITECTURE.md#L758-L759)).

## Why

"A milestone that streams is done when its session report passes these, not when it looks right" ([docs/ROADMAP.md § Quality gates](code:docs/ROADMAP.md#L30-L32)). Bug-report dumps carry the reports of their range ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L385-L388)).

<!-- block 01M8636AV3SXZF496MK9C32GH2 -->

## Related

- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)

<!-- block 01M890DFK2GWA2YQ15ANEHQNC3 -->

## What it talks to

- written by [openloopd session](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R4479X50CVGH7VN917T) for one report per session ([session.rs:18](code:apps/openloopd/src/session.rs#L18), [report.rs:176-192](code:apps/openloopd/src/report.rs#L176-L192))
- read by [openloopd telemetry](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS) for the bug-report dump ([mod.rs:376](code:apps/openloopd/src/telemetry/mod.rs#L376))
- read by [openloop-e2e](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR) for judging the run ([main.rs:245](code:packages/rust/e2e/src/main.rs#L245), [main.rs:289](code:packages/rust/e2e/src/main.rs#L289))
