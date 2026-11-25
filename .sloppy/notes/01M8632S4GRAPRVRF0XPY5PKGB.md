---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S4GRAPRVRF0XPY5PKGB
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g2
tags:
  - invariant
  - quest
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
    label: constrains
    direction: to
title: "An encoded frame is never discarded for want of a decoder buffer: it waits"
created: 2026-11-24T06:14:53.328Z
updated: 2026-11-25T09:26:19.865Z
appearance:
  preview: 01M8632S39N8JP4WN999TMP3HF
---

<!-- block 01M8632S4HNMPHXVDZCY7R3ZNC -->

## The invariant

"An encoded frame is never discarded for want of a decoder buffer: it waits. Only a backlog that would add visible latency is cut, and then the stream skips to the next keyframe so the reference chain is never broken" ([decoder.rs](code:apps/quest/src/decoder.rs#L1-L5)). Decoded images bind to a GL external texture through an EGLImage, with no pixel copies ([video.rs](code:apps/quest/src/video.rs)).

## Why

It is a quality gate: encoded frames discarded by the client decoder, 0 ([docs/ROADMAP.md](code:docs/ROADMAP.md#L43)).

<!-- block 01M8636AV64B5KW5KGN789DQ95 -->

## Related

- [Quality gates: a streaming milestone is done when its session report passes, not when it looks right](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T1XXP8NQJDYBPV09YZY)
