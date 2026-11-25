---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1f
tags:
  - invariant
  - overview
  - protocol
title: "The wire protocol grows without a version bump: unknown kinds skipped, fields only appended"
created: 2026-11-24T05:59:28.683Z
updated: 2026-11-25T09:26:01.568Z
appearance:
  mark_radius: large
  preview: 01M8632RZVJX0S1FANRSWA1WSY
---

<!-- block 01M8626J5B2MSBE40BV9VSVVZH -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8632RZ4YZ4WQW7Z9P3P5BPD -->

## What it decides

The protocol between `openloopd` and a headset client is shared by both ends and transport-agnostic: a stream link frames messages with [StreamDecoder](code:packages/rust/protocol/src/codec.rs#StreamDecoder); a datagram link would carry one per datagram ([lib.rs](code:packages/rust/protocol/src/lib.rs)). It grows without a version bump because receivers tolerate what they do not know: an unknown message kind is skipped, and fields are only ever appended — a receiver ignores trailing bytes and defaults an appended field the sender did not write. Any other change bumps [PROTOCOL\_VERSION](code:packages/rust/protocol/src/lib.rs#PROTOCOL_VERSION) ([lib.rs header](code:packages/rust/protocol/src/lib.rs#L1-L11)).

## Why

Protocol 2 was "required once" in R2 S0 "so later stages need no lockstep update" of the Quest APK ([docs/ROADMAP.md § R2 stages](code:docs/ROADMAP.md#L22)). Messages are in [message.rs](code:packages/rust/protocol/src/message.rs#Message).

<!-- block 01M8626J5BCYJM93KN10WX1MZZ -->

## The folder

[packages/rust/protocol](code:packages/rust/protocol)

<!-- block 01M8626J5CBCZWZCAXNPRA7VGK -->

## Start here

- [src/lib.rs](code:packages/rust/protocol/src/lib.rs)
- [Cargo.toml](code:packages/rust/protocol/Cargo.toml)

<!-- block 01M8636AV68CAHC8SNQQAWNE52 -->

## Related

- [The Mac never assumes a headset: the client's device profile configures it](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S0712190K7Q836X8CFG)
- [ClientStats: the headset's own numbers, once a second, fields only appended](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RPS3JVVJBMDK4N1AA5Z)

<!-- block 01M890DFK0T9B93V6VVKVA7DXD -->

## What it talks to

- used by [openloop-runtime](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT) for the device profile, haptics and messages it exchanges with the headset ([Cargo.toml:19](code:packages/rust/runtime/Cargo.toml#L19), [link.rs:13](code:packages/rust/runtime/src/link.rs#L13))
- used by [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for the wire messages its link sends and receives ([Cargo.toml:11](code:packages/rust/stream/Cargo.toml#L11), [link.rs:16](code:packages/rust/stream/src/link.rs#L16))
- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for the library messages to the headset ([Cargo.toml:18](code:apps/openloopd/Cargo.toml#L18), [library.rs:15](code:apps/openloopd/src/library.rs#L15))
- used by [Quest client](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57) for the wire messages ([Cargo.toml:16](code:apps/quest/Cargo.toml#L16), [net.rs:15](code:apps/quest/src/net.rs#L15))
- used by [openloop-playout](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X) for the headset clock's time type ([Cargo.toml:9](code:packages/rust/playout/Cargo.toml#L9), [playout.rs:16](code:packages/rust/playout/src/playout.rs#L16))
- used by [openloop-fake-headset](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ) for the messages it plays the headset's part with ([Cargo.toml:16](code:packages/rust/fake-headset/Cargo.toml#L16), [video.rs:5](code:packages/rust/fake-headset/src/video.rs#L5))
- implemented by [Stream link and transports](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1) for the TCP framing on port 47800 ([link.rs:16](code:packages/rust/stream/src/link.rs#L16), [link.rs:191](code:packages/rust/stream/src/link.rs#L191))
