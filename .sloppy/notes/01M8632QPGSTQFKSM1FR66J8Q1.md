---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b1
tags:
  - build
  - decision
  - runtime
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: "OpenLoop is not installed system-wide: apps get it through XR_RUNTIME_JSON"
created: 2026-11-24T06:14:51.856Z
updated: 2026-11-25T09:26:17.569Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QPHWHJ3EA7KC87QH311 -->

## What it decides

[scripts/run.sh](code:scripts/run.sh) builds the runtime, makes sure this checkout's `openloopd` is running (`openloopd.sh ensure`), writes a manifest to `build/openloop_runtime.json` and starts the app with `XR_RUNTIME_JSON` pointing at it, "so OpenLoop is not installed system-wide" ([README § Run an OpenXR app](code:README.md#L321-L325)). The app library does the same for every app it starts unless told not to ([launch.rs](code:apps/openloopd/src/launch.rs#RUNTIME_JSON_VAR)): the manifest is `OPENLOOP_RUNTIME_JSON`, else the one `run.sh` wrote, else one `openloopd` writes for the checkout's built dylib ([docs/ARCHITECTURE.md § App library, Runtime](code:docs/ARCHITECTURE.md#L220-L227)).

The loader handshake itself is [negotiate.rs](code:packages/rust/runtime/src/negotiate.rs#xrNegotiateLoaderRuntimeInterface).

## Not yet

Registering OpenLoop as the system's OpenXR runtime, and pairing, are not started (R7) ([README § Not yet](code:README.md#L132-L133), [docs/ROADMAP.md](code:docs/ROADMAP.md#L12)).

<!-- block 01M890DFK25SBJEJDGXP492X4Q -->

## What it talks to

- written by [openloopd app library](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR) for the manifest each launched app gets as XR_RUNTIME_JSON ([launch.rs\:17](code:apps/openloopd/src/launch.rs#L17), [launch.rs\:153-158](code:apps/openloopd/src/launch.rs#L153-L158))
- written by [Scripts](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB) for run.sh's build/openloop\_runtime.json ([run.sh\:28](code:scripts/run.sh#L28), [run.sh\:43](code:scripts/run.sh#L43))
