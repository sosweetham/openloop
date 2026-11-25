---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S1RXYY7MQQCKH59MC82
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
address: 1f3
tags:
  - audio
  - format
  - protocol
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
    label: constrains
    direction: to
title: "Audio messages carry 16-bit PCM in the headset's own format, opened by AudioStart on every link"
created: 2026-11-24T06:14:53.240Z
updated: 2026-11-25T09:26:19.781Z
appearance:
  preview: 01M8632RZVJX0S1FANRSWA1WSY
---

<!-- block 01M8632S1SMKFBPN15CG2G15AF -->

[packages/rust/protocol/src/message.rs#AudioPacket](code:packages/rust/protocol/src/message.rs#AudioPacket)

<!-- block 01M8632S1SS998W7RJSVPJJPD6 -->

## The format

A stream opens with `AudioStart` (again on every new link), ends with `AudioStop`, and a headset in another format gets a new stream ([docs/ARCHITECTURE.md § Audio](code:docs/ARCHITECTURE.md#L449-L450)). Packets are [AudioPacket](code:packages/rust/protocol/src/message.rs#AudioPacket) of at most 480 frames and 2 channels, with sequence numbers, frame indices and a presentation time on the headset's clock ([MAX\_AUDIO\_FRAMES](code:packages/rust/protocol/src/message.rs#MAX_AUDIO_FRAMES)).

The fake headset checks exactly these rules: only to a client that plays audio, one stream at a time, started before its packets, sequence and frame numbers without overlap, presentation times spaced by their frames ([fake-headset audio.rs](code:packages/rust/fake-headset/src/audio.rs)).

<!-- block 01M8636AV63517J69Y6FT4F70R -->

## Related

- [Audio: a Core Audio process tap on the app in front, muted on the Mac only while read](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY)
- [Playout: play each frame at its presentation time on the output's own clock](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5AP96ZDJ84ND8DX52X)
