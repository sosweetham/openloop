---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ8F1DFTJEKE6DFS56K17M
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZDFXCE40HQRRMBHTMQS5M4
address: 1g10d
tags:
  - decision
  - quest
  - media
title: "A movie's pictures keep their cadence on the display's frames, at a refresh that suits the movie"
created: 2026-12-08T10:12:47.000Z
updated: 2026-12-08T10:12:47.000Z
---

<!-- block 01M9AJ8FZRFQ2PY2HADC0Q14KP -->

[pace_on](code:apps/quest/src/media.rs#pace_on) · [Cadence](code:apps/quest/src/media.rs#Cadence) · [refresh.rs](code:apps/quest/src/refresh.rs) · [match_refresh](code:apps/quest/src/headset.rs#match_refresh)

<!-- block 01M9AJ8G00GJRYC2KQ9PESVXVR -->

## What it decides

Each picture is given a display frame: the frame the last picture went to plus the frames between their times, unless that lands more than three quarters of a frame from its own time. The render thread publishes the display time and period of the frame it last took a picture for, and the movie's thread releases a picture once its frame is the next. With Match frame rate on, the display runs at a refresh the movie's rate goes into: 72 Hz for a film, 120 Hz (else 90) for 30 and 60 fps, 120 Hz for 25 and 50, and 90 Hz again when the movie ends.

<!-- block 01M9AJ8G0AYTV7VT8K2YEPGGC2 -->

## Why

Released by the clock alone, half a frame ahead, a 23.976 fps picture whose time sits near a frame's edge flips between two frames with the smallest jitter in the render loop or the clock, and 3:3 becomes 2:4 now and then, a visible stutter in a pan. Holding the cadence turns that into one longer picture every 13.9 s at 72 Hz, the least a film can do on a display not at its rate, and 4-4-4-3 at 90 Hz ([the host tests](code:apps/quest/src/media.rs#a_film_keeps_an_even_cadence_and_skips_nothing)). At 72 Hz each picture is three frames, every one the same length.
