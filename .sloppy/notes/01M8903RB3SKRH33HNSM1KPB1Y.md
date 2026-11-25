---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RB3SKRH33HNSM1KPB1Y
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6h
tags:
  - openloopd
  - transport
title: "openloopd's adb keeper: the adb reverse tunnel to port 47800"
created: 2026-11-25T09:20:42.852Z
updated: 2026-11-25T09:26:01.570Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M890DFJYGPQV141KE3WQ9KT0 -->

[apps/openloopd/src/adb.rs](code:apps/openloopd/src/adb.rs)

<!-- block 01M8903RB4QKV75WBM0A0HZRM1 -->

## What it is

Keeps the headset's `adb reverse` tunnel up while a headset is attached: the Quest client connects to its own `127.0.0.1:47800`, which adb carries to `openloopd`'s listener ([adb.rs header](code:apps/openloopd/src/adb.rs#L1-L3)). Devices are followed through the adb server's `host:track-devices-l` service, so nothing polls while no headset is attached; the reverse is re-checked every few seconds, and with no adb server running `openloopd` starts one ([adb.rs](code:apps/openloopd/src/adb.rs#L5-L10), [Keeper](code:apps/openloopd/src/adb.rs#L175)).

<!-- block 01M890DFK2T84WJVRYEPZGBEEZ -->

## What it talks to

- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for the adb devices Status shows; the adb reverse tunnel ([control.rs:26](code:apps/openloopd/src/control.rs#L26), [main.rs:65](code:apps/openloopd/src/main.rs#L65))
