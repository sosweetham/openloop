---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NNHHQHFXG5BYW5KEGAB
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b9
tags:
  - decision
  - roadmap
  - runtime
  - transport
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: "OPENLOOP_INPROCESS keeps the pre-openloopd path until S5, for comparisons"
created: 2026-11-24T06:15:55.314Z
updated: 2026-11-25T09:26:20.629Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8634NNMRV3W0H60PZBCEAZ1 -->

[packages/rust/runtime/src/link.rs#L1-L3](code:packages/rust/runtime/src/link.rs#L1-L3)

<!-- block 01M8634NNNHASHPCZ8JH5G77J0 -->

## What it decides

With `OPENLOOP_INPROCESS=1` the runtime runs the headset link inside the app's own process, as before R2, binding the headset's port itself — so `openloopd` must be stopped first ([link.rs](code:packages/rust/runtime/src/link.rs#L1-L3), [docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L774-L775)). It listens only on loopback: USB networking is `openloopd`'s alone ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L548)).

## Why keep it

It is kept "for A/B comparisons until S5", when it is deleted ([docs/ROADMAP.md § R2 stages](code:docs/ROADMAP.md#L27)). `scripts/e2e.sh --inprocess` needs no signing certificate because of it ([README § Tests](code:README.md#L552)).

<!-- block 01M8636AV3SWERY9RYJY568AXG -->

## Related

- [Off port 47800, openloopd leaves adb, USB networking and the I/O Registry alone](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0HJRSB9QK1Q8BFK96Y)
- [Testing: cargo test never touches a headset; e2e runs hello\_xr against a fake one](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR)
