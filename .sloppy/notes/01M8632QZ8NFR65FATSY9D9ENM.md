---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d2
tags:
  - decision
  - invariant
  - openloopd
  - stream
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R5HRJGK3243QENF0DY3
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ
    label: constrains
    direction: to
title: "The headset shows the session begun last, and every stream opens with a ServerHello and a keyframe"
created: 2026-11-24T06:14:52.136Z
updated: 2026-11-25T09:26:18.232Z
appearance:
  preview: 01M8632QYJFM9NV4YH0MNXE2XP
---

<!-- block 01M8632QZ83EG214M7QG7RETC2 -->

## What it decides

One session's video and sound at a time: the session begun last is in front ([stage.rs](code:apps/openloopd/src/stage.rs#Stage)). `openloopd` puts each access unit's display time on the headset's clock, opens every stream with a `ServerHello` and a keyframe (asking the app for one through the session's keyframe-request counter when it must) and sends `StreamEnded` when that session ends or its app's connection dies ([stage.rs header](code:apps/openloopd/src/stage.rs#L1-L4), [docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L746-L753)).

A frame reaching `openloopd` more than half a second after both its display time and its encoding — the backlog of a stall on the way to the headset — is dropped and the stream resumes at a keyframe ([STALE\_NS](code:apps/openloopd/src/stage.rs#STALE_NS)). A frame the app ended late (an app stalled loading) is encoded late, is the newest picture, and goes on at once with the pose it was rendered for, so the stream needs no keyframe ([stale](code:apps/openloopd/src/stage.rs#stale)); the headset holds the last frame world-locked meanwhile and fades it after 1 s ([hold.rs](code:apps/quest/src/hold.rs)).

## Why

The headset can join or recover only at a keyframe; the encoder writes parameter sets on every keyframe for that reason ([encoder.rs](code:packages/rust/stream/src/encoder.rs#L1-L4)). The fake headset fails a run if any stream does not start with a keyframe ([fake-headset video.rs](code:packages/rust/fake-headset/src/video.rs)).

<!-- block 01M8636AV31AN3N4S24FKWVBJF -->

## Related

- [Encoder: HEVC 150 Mbps, RealTime off, a warm-up frame, spatial AQ and low-latency rate control off](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RXBMKN37ECWR68HEXBH)
- [The fake headset reproduces stalls, keyframe requests and clock drift](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J53W9501KCFXNP7K2GJ)
