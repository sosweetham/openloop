---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QVZ3THRRXTYHNFBZB11
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c1
tags:
  - decision
  - ipc
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
title: "The tree's one Objective-C file declares the NSXPC protocol and implements nothing"
created: 2026-11-24T06:14:52.031Z
updated: 2026-11-25T09:26:17.847Z
appearance:
  preview: 01M8632QVPB8HHNW8QA5S2SQAP
---

<!-- block 01M8632QW0YJP9CZMFZY3JKJSJ -->

## What it decides

[OpenLoopIPC.m](code:packages/rust/ipc/objc/OpenLoopIPC.m) holds the `@protocol` between the runtime and `openloopd` and a C function returning it, compiled by the crate's [build.rs](code:packages/rust/ipc/build.rs). It declares and never implements; every method lives in Rust (objc2 for NSXPC, hand-written libxpc FFI in [xpc.rs](code:packages/rust/ipc/src/xpc.rs)). No other Objective-C enters the tree ([AI.md](code:AI.md#L28-L32)).

## Why

`NSXPCInterface` accepts only protocol metadata emitted by clang ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L59-L63)). Rust's reply blocks need clang's block type signatures too, or NSXPC refuses them; [encoding.rs](code:packages/rust/ipc/src/control/encoding.rs) carries them and a test compares them with the protocol's encodings. A signature change means changing that encoding and bumping `IPC_VERSION` ([OpenLoopIPC.m](code:packages/rust/ipc/objc/OpenLoopIPC.m#L1-L5), [lib.rs](code:packages/rust/ipc/src/lib.rs#IPC_VERSION)).
