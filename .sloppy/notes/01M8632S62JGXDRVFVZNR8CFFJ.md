---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S62JGXDRVFVZNR8CFFJ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g4
tags:
  - decision
  - quest
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZYV9DCHHEYH07ZZ4BCD
    label: constrains
    direction: to
title: "Ask the compositor for sharpening and supersampling, and drop the settings if a frame is refused"
created: 2026-11-24T06:14:53.378Z
updated: 2026-11-25T09:26:19.941Z
appearance:
  preview: 01M8632S39N8JP4WN999TMP3HF
---

<!-- block 01M8632S631AZ7CDRYR4XYA8N1 -->

## What it decides

The video layer asks for quality sharpening (Meta Quest Super Resolution) and the menu for quality supersampling through `XR_FB_composition_layer_settings`, with `XR_META_automatic_layer_filter`'s automatic bit where offered so the compositor filters only where it helps. "A runtime that refuses a frame for its layer settings gets the stream without them from then on." The menu's Sharpening switch turns it off for comparison ([docs/ARCHITECTURE.md § Headset](code:docs/ARCHITECTURE.md#L674-L680), [headset.rs](code:apps/quest/src/headset.rs)).

## Open

Meta documents only sharpening for projection layers, and its effect "cannot be measured off the headset".
