---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ8F0FVTJF9FS1972PVVR0
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZDFXCE40HQRRMBHTMQS5M4
address: 1g10a
tags:
  - decision
  - quest
  - media
title: "HDR movies go to the headset as they are and are tone-mapped there"
created: 2026-12-08T10:12:47.000Z
updated: 2026-12-08T10:12:47.000Z
---

<!-- block 01M9AJ8FZT4BB3CZMYC6DZWFBG -->

[apps/quest/src/hdr.rs](code:apps/quest/src/hdr.rs) · [apps/quest/src/render.rs](code:apps/quest/src/render.rs#fragment) · [Caps](code:apps/openloopd/src/media/player.rs#Caps)

<!-- block 01M9AJ8G00FT223M2NJ3GFF00V -->

## What it decides

A movie in HEVC Main 10 with PQ or HLG is sent to the headset as it is, its Dolby Vision RPU stripped, whenever the headset says in `DeviceProfile::hdr` that it tone-maps that transfer. The headset draws each new picture through a shader that takes every tap to light (PQ's EOTF, or HLG's inverse OETF and OOTF), maps it to the display's white by the BT.2390 EETF on its brightest channel, converts BT.2020 to BT.709 and dithers it into the sRGB swapchain. Where the headset does not say so, the Mac tone-maps with VideoToolbox, as before.

<!-- block 01M9AJ8G07SZRTYAAY495500XZ -->

## Why

The Quest 3's panel has no HDR mode, so an HDR film has to be tone-mapped somewhere. On the Mac that costs a full decode and re-encode of 4K Main 10 and a generation of compression; sent as it is, the film keeps every bit it was mastered with, and the headset's GPU does the mapping in the pass that already draws each picture, at 24 pictures a second. The Mac path stays as the fallback, and for lower rungs.

<!-- block 01M9AJ8G0E8K4EZA6SCMHE94FR -->

## Not yet seen on a headset

The shader samples the decoder's image through `samplerExternalOES`, trusting the driver to convert Y'CbCr to R'G'B' with BT.2020's matrix and limited range, as the buffer's dataspace says. Whether it does is the first check on a headset (spike S1); the others to try are `GL_EXT_YUV_target` and MediaCodec's `color-transfer-request`. Until it has been seen to be right, the headset offers HDR only when `debug.openloop.hdr=1`, and the Mac tone-maps.
