---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QTM95FQVNED7SJJH80V
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b10
tags:
  - known-issue
  - openloopd
  - roadmap
  - runtime
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: known issue in
    direction: to
title: "When openloopd exits, sessions go to LOSS_PENDING"
created: 2026-11-24T06:14:51.988Z
updated: 2026-11-25T09:26:17.807Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QTN6RCJ3DX0BJX0PS0D -->

## What happens

An `openloopd` that exits takes its sessions with it: the runtime queues `XR_SESSION_STATE_LOSS_PENDING` and the session's frame calls return `XR_SESSION_LOSS_PENDING` until the app destroys it ([session.rs](code:packages/rust/runtime/src/session.rs#L119-L125)). An app that then makes a new session, as `hello_xr` does, streams again through the relaunched `openloopd`; one that ignores the loss keeps running without video ([docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L769-L773)).

While `openloopd` is gone the runtime holds the last pose and paces itself, and `xrWaitSwapchainImage` returns `XR_TIMEOUT_EXPIRED` instead of waiting on a dead peer ([docs/ARCHITECTURE.md § Failures](code:docs/ARCHITECTURE.md#L94-L98)).

## Open

Keeping sessions across an `openloopd` restart is R2 S5. Until then restarting `openloopd` — including from the desktop app's Restart — ends running sessions ([README § Not yet](code:README.md#L130-L131)).

<!-- block 01M8636AV3FVGB84HQ21ZS4WXK -->

## Related

- [Restart is an exit that launchd's KeepAlive undoes after one second](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NSREQRHK8K0MH0360E8)
- [Roadmap: R2 is at stage S2 — openloopd owns the headset and plays the app's sound](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4XKY084MSMJ3NQM17Q)
