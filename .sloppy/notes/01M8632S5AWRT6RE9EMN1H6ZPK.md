---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S5AWRT6RE9EMN1H6ZPK
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g3
tags:
  - decision
  - known-issue
  - quest
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
    label: constrains
    direction: to
title: "Texture coordinates are highp: Adreno runs mediump as fp16"
created: 2026-11-24T06:14:53.354Z
updated: 2026-11-25T09:26:19.906Z
appearance:
  preview: 01M8632S39N8JP4WN999TMP3HF
---

<!-- block 01M8632S5BXBK1CF5741BY2VJM -->

## What it decides

The client sizes its eye swapchains from each `ServerHello` — texel for texel with the stream's eye — honours MediaCodec's crop rectangle, and computes texture coordinates in `highp` ([render.rs](code:apps/quest/src/render.rs#L19-L24)).

## Why

"Adreno runs `mediump` as fp16, which cannot address a 3000-texel-wide video, so the right eye repeated 703 of its 1680 columns and menu text measured 24.7 dB in it (28.0 in the left)" ([docs/ARCHITECTURE.md § Headset](code:docs/ARCHITECTURE.md#L670-L674)). The client logs how many bits `mediump` has, so the trap shows on new hardware.

<!-- block 01M8636AV6BARP08Y0RM7QNA0K -->

## Related

- [Video quality: resample once on the Mac, decode texel for texel, magnify once on the headset](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RT57XEXT667T3BYWR5F)
