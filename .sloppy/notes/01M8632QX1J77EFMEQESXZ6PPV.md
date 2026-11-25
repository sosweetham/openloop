---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QX1J77EFMEQESXZ6PPV
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c4
tags:
  - invariant
  - ipc
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: constrains
    direction: to
title: Every field in a session region has exactly one writing process
created: 2026-11-24T06:14:52.065Z
updated: 2026-11-25T09:26:17.942Z
appearance:
  preview: 01M8632QVPB8HHNW8QA5S2SQAP
---

<!-- block 01M8632QX15QQBNJ2YKTJBGWTX -->

## The invariant

`openloopd` creates an `xpc_shmem` region per client and passes it over the connection; every field has exactly one writing process ([region.rs](code:packages/rust/ipc/src/region.rs#SessionLayout), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L65-L67)).

## Why

"So a crashed peer leaves nothing locked" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L66-L67)). When an app dies, `openloopd` signals that client's events past any pending wait so its own queue never stalls, drops the client's textures and keeps the headset link; a runtime whose region's heartbeat (beaten every 100 ms, [daemon.rs](code:apps/openloopd/src/daemon.rs#HEARTBEAT)) is a second old holds the last pose and stops streaming ([docs/ARCHITECTURE.md § Failures](code:docs/ARCHITECTURE.md#L94-L98), [§ Today](code:docs/ARCHITECTURE.md#L752-L753)).
