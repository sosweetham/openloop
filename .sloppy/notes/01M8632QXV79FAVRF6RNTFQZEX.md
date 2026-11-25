---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXV79FAVRF6RNTFQZEX
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c6
tags:
  - build
  - decision
  - ipc
  - security
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: constrains
    direction: to
title: The runtime trusts only an openloopd signed as dev.openloop.openloopd by its team
created: 2026-11-24T06:14:52.091Z
updated: 2026-11-25T09:26:18.090Z
appearance:
  preview: 01M8632QY1WXHB8KF15V7FHYZ8
---

<!-- block 01M8632QXV8PY3ZPHNXXPYGDBX -->

[packages/rust/ipc/src/lib.rs#openloopd\_requirement](code:packages/rust/ipc/src/lib.rs#openloopd_requirement)

<!-- block 01M8632QXVDCEXCWDY87BTTC9X -->

## What it decides

The runtime talks to nothing that fails [openloopd\_requirement](code:packages/rust/ipc/src/lib.rs#openloopd_requirement): the fixed identifier `dev.openloop.openloopd`, signed by the team the runtime was built for, `OPENLOOP_TEAM_ID`, which [scripts/signing.sh](code:scripts/signing.sh) reads from the signing certificate's subject OU. A build without a team checks the identifier alone, and `cargo` warns ([docs/ARCHITECTURE.md § Identity](code:docs/ARCHITECTURE.md#L100-L108), [README § Sign and start openloopd](code:README.md#L252-L270)).

## Why

"Any process of the user's can register a Mach service name, but not sign as `openloopd`" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L105-L107)).

`openloopd` is signed with an Apple Development identity, hardened runtime and the `audio-input` entitlement ([openloopd.entitlements](code:apps/openloopd/openloopd.entitlements)), and embeds an Info.plist ([Info.plist](code:apps/openloopd/Info.plist)) so the audio-capture grant survives rebuilds (see the audio permission note).

<!-- block 01M8636AV2E90PZK3NE3CRK1VZ -->

## Related

- [The capture permission belongs to the installed binary, granted once as a launchd job](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R6VZ4ZVY4A50KGF4P84)
- [The team is read from the signing certificate's OU and built into the runtime](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T6FQDDBCGY3XJGG506E)
