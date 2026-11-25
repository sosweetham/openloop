---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QSTWF9DNMD83CGCCVTP
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b8
tags:
  - decision
  - ipc
  - runtime
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: No trusted openloopd means xrCreateInstance fails at once
created: 2026-11-24T06:14:51.963Z
updated: 2026-11-25T09:26:17.789Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QSVT4JC35S1QY7RW72D -->

[packages/rust/runtime/src/link.rs#L170-L180](code:packages/rust/runtime/src/link.rs#L170-L180)

<!-- block 01M8634NK7B7G5HT28Q5ECKWD1 -->

## What it decides

The runtime connects to `openloopd`'s Mach service with `NSXPCConnection` when the app creates its first instance; if it cannot reach an `openloopd` it trusts, `xrCreateInstance` fails at once with `XR_ERROR_RUNTIME_UNAVAILABLE` ([link.rs](code:packages/rust/runtime/src/link.rs#L170-L180), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L53-L57)). `OPENLOOP_SERVICE` points it at another Mach service, which is how tests reach their own `openloopd`.

It is the first troubleshooting entry: check `openloopd.sh status`, its log and the signing setup ([README § Troubleshooting](code:README.md#L567-L569)).

<!-- block 01M8636AV2NNXWYW1XTAR8Z0N8 -->

## Related

- [The runtime trusts only an openloopd signed as dev.openloop.openloopd by its team](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXV79FAVRF6RNTFQZEX)
- [openloopd is a launchd agent with no Dock icon; ensure keeps the headset link across app relaunches](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QYSAWJ1J43DMPKTEHR4)
