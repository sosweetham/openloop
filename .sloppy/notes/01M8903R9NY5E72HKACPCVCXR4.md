---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R9NY5E72HKACPCVCXR4
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
address: 1d7f
tags:
  - audio
  - openloopd
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH
    label: sends to
    direction: to
title: "openloopd's audio path: the front app's sound from capture to the headset"
created: 2026-11-25T09:20:42.805Z
updated: 2026-11-25T09:26:16.843Z
appearance:
  preview: 01M8632R5G4PXDZV3HXDDD1ERP
---

<!-- block 01M890DFJY3E5B1BZM4A7ZWMQF -->

[apps/openloopd/src/audio.rs](code:apps/openloopd/src/audio.rs)

<!-- block 01M8903R9PQQ0RYC61Z4N38C7A -->

## What it is

The foreground app's sound, from capture to the headset: one `openloop-audiotap` capture pointed at the PID of whichever session is in front, and a thread that converts its packets to the headset's format and sends them through the stage ([audio.rs header](code:apps/openloopd/src/audio.rs#L1-L3)). The rate conversion is [convert.rs](code:apps/openloopd/src/convert.rs) and the permission step [permission.rs](code:apps/openloopd/src/permission.rs).

The Core Audio tap is never touched before the System Audio Recording permission step has passed, nor after anything suggested a prompt may be pending ([audio.rs header](code:apps/openloopd/src/audio.rs#L5-L8)).

<!-- block 01M890DFK14VM8DWAH49AV2DQ6 -->

## What it talks to

- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for audio status and the permission step; the front app's sound ([control.rs\:27](code:apps/openloopd/src/control.rs#L27), [control.rs\:31](code:apps/openloopd/src/control.rs#L31), [daemon.rs\:18](code:apps/openloopd/src/daemon.rs#L18))
- uses [openloop-audiotap](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY) for the process tap, the packetizer and the permission probe ([audio.rs\:19](code:apps/openloopd/src/audio.rs#L19), [permission.rs\:17](code:apps/openloopd/src/permission.rs#L17))
- uses [openloopd stage](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3) for sending the converted sound ([audio.rs\:29](code:apps/openloopd/src/audio.rs#L29), [audio.rs\:536](code:apps/openloopd/src/audio.rs#L536))
- sends to [Quest audio](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8907007HW0V3D7CVG5ATMAH) for the app's sound, as Audio messages ([audio.rs\:536](code:apps/openloopd/src/audio.rs#L536), [stage.rs\:176](code:apps/openloopd/src/stage.rs#L176))
