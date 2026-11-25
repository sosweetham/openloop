---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T6FQDDBCGY3XJGG506E
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
address: 1k1
tags:
  - build
  - decision
  - security
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
title: "The team is read from the signing certificate's OU and built into the runtime"
created: 2026-11-24T06:14:54.415Z
updated: 2026-11-25T09:26:20.438Z
appearance:
  preview: 01M8632QNXQZH6PCSFFG4PME3B
---

<!-- block 01M8632T6GHYH7W966S9B0KYJ1 -->

## What it decides

`openloop_signing` takes `OPENLOOP_SIGN_IDENTITY` from the environment, else from `~/Library/Application Support/OpenLoop/signing.env`, else the only Apple Development certificate in the keychain (several is an error that lists them); `OPENLOOP_TEAM_ID` is read from that certificate's subject OU ([signing.sh](code:scripts/signing.sh#L1-L45)). Both are exported "so cargo builds openloop-ipc with the team the runtime requires of openloopd" ([ipc build.rs](code:packages/rust/ipc/build.rs), [TEAM\_ID](code:packages/rust/ipc/src/lib.rs#TEAM_ID)).

## Why

So `run.sh` can sign `openloopd` again whenever it changes, with nothing to set when there is one certificate ([README § Sign and start openloopd](code:README.md#L252-L270)); and so the runtime's trust check names the right team (see the identity note under IPC).

<!-- block 01M8636AV8GCM67ATZSFBHYDAF -->

## Related

- [The runtime trusts only an openloopd signed as dev.openloop.openloopd by its team](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXV79FAVRF6RNTFQZEX)
