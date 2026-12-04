---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZDFXCE40HQRRMBHTMQS5M4
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g10
tags:
  - decision
  - quest
  - media
title: "A movie's pictures are released to the reader only when the media clock comes to them"
created: 2026-12-04T02:17:50.000Z
updated: 2026-12-04T02:17:50.000Z
---

<!-- block 01M8ZDFXCF9GRN0HAXBRHDB014 -->

[apps/quest/src/movie.rs](code:apps/quest/src/movie.rs) · [pace](code:apps/quest/src/media.rs#pace) · [apps/quest/src/cinema.rs](code:apps/quest/src/cinema.rs)

<!-- block 01M8ZDFXCG6BWGW2CAH14B9A1X -->

## What it decides

A movie is decoded by MediaCodec into an `AImageReader`, like the stream, but its decoder thread holds each decoded picture and releases it to the reader only once the `MediaClock` has come to it ([movie.rs](code:apps/quest/src/movie.rs)). The render thread does no more than take the reader's newest image each frame and draw it onto the screen ([cinema.rs](code:apps/quest/src/cinema.rs)). Which pictures go is [pace](code:apps/quest/src/media.rs#pace), tested on the host: of the pictures due, only the newest is shown and the older are let go; a paused clock shows the picture at the pause and never one past it ([shown\_at](code:apps/quest/src/media.rs#shown_at)).

A picture is due once it would be seen by its time: the render thread measures, every frame, how far ahead of now the frame it is about to draw will be displayed, and adds half a display frame, so that a picture is seen within half a frame of its time ([headset.rs](code:apps/quest/src/headset.rs#set_lead)).

<!-- block 01M8ZDFXCH6AE2AVTEQNHRZJC7 -->

## Why

The reader keeps no order the render thread could use: `acquire_latest_image` hands over the newest image and drops the rest. Released early, a movie's pictures would show as fast as they decode, ahead of the sound. Pacing on the render thread instead would have it hold acquired images and tell segments apart, and it already has a frame to present. The decoder thread knows the segment of every unit it feeds, and a seek flushes it, so it is the one place where every picture's media time means something.

<!-- block 01M8ZDFXCJ9GJMM9K9CCRWMG4D -->

## The run-up before a segment's clock

A seek starts a segment at the keyframe before the position, and openloopd sends the pictures from there to the position at once, only to be decoded. It sends the segment's clock as soon as it has read the first block at or after the position, and that block after the clock ([set\_clock](code:apps/openloopd/src/media/player.rs#set_clock), [reached\_start](code:apps/openloopd/src/media/player.rs#reached_start)). So every picture decoded before its segment's clock is run-up, and all but the newest are let go as they come. Held instead, they would fill the decoder's few output buffers and stall it until the clock came, and the run-up would then have to decode within the preroll.

<!-- block 01M8ZDFXCK410Y7B0KPQAEWDGH -->

## Candidates

- None of this has run on a headset yet. The first check is a 24 fps film against its sound: a picture early or late shows as lips out of step.
- 10-bit HDR video is decoded and shown without tone mapping.
- The render thread never sends what the menu asks of the media: [Net::post](code:apps/quest/src/net.rs#post) has a thread of its own write it, as [the render thread never sends](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SACPM9SNX49133FAVPK) asks.
