---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ93YPFFZZ9TVFJ7EHZHPX
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g11
tags:
  - decision
  - quest
  - media
title: "Picture subtitles are their own layer, over their place on the movie's picture"
created: 2026-12-08T16:00:00.000Z
updated: 2026-12-08T16:00:00.000Z
---

<!-- block 01M9AJ9ASEZKBNTE98F7VQCCT6 -->

[apps/quest/src/caption_image.rs](code:apps/quest/src/caption_image.rs) · [part](code:apps/quest/src/screen.rs#part) · [image_caption](code:apps/quest/src/cinema.rs#image_caption)

<!-- block 01M9AJ9BRPPM9MTP8P2SJ7SYY3 -->

## What it decides

A picture subtitle is painted into a 2048x512 layer and placed on the screen's own plane or cylinder at the part of the picture its rectangles cover ([part](code:apps/quest/src/screen.rs#part)), mapping the subtitle's canvas onto the picture where the canvas letterboxes it. A subtitle authored in the black bars of a 16:9 canvas over a 2.39:1 film is moved inside the picture, 3% from its edge, since the headset shows the picture without the bars. Each lasts until the next, as PGS and VobSub define them.

## Why

The text captions' layer runs along the bottom of the screen at a fixed size, which would rescale a picture subtitle and lose where the film put it (some sit at the top, or by a speaker). A layer of its own keeps its texels at the canvas's size up to two lines of 1080p, and costs a texture upload only when the subtitle changes.
