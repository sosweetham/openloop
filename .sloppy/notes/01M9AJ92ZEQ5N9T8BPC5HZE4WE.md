---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ92ZEQ5N9T8BPC5HZE4WE
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d17
tags:
  - decision
  - openloopd
  - media
  - quest
title: "Forced captions are the main picture track shown forced-only, and each movie's choice of tracks is remembered by the headset"
created: 2026-12-08T16:00:00.000Z
updated: 2026-12-08T16:00:00.000Z
---

<!-- block 01M9AJ9ASEECT4TTNCM9G08KP0 -->

[apps/openloopd/src/media/tracks.rs](code:apps/openloopd/src/media/tracks.rs) · [apps/quest/src/choices.rs](code:apps/quest/src/choices.rs) · [apps/quest/src/menu/tracks.rs](code:apps/quest/src/menu/tracks.rs)

<!-- block 01M9AJ9BRPDG1791A50QSAPJ89 -->

## What it decides

When a movie starts, the Mac picks its sound and subtitles from the wearer's languages (the headset's system languages), the policy for when subtitles show (foreign speech by default) and what the wearer last chose for that file ([choose](code:apps/openloopd/src/media/tracks.rs#choose)). Sound in a language the wearer reads needs only the captions the film means everyone to read: a track the file marks forced, or else the main picture track in that language shown forced-only, since Blu-rays mark those captions inside it rather than in a track of their own. Sound in another language takes the whole subtitles in the wearer's first language that has them, preferring plain over SDH and commentary.

The wearer changes any of it from the Tracks page under Playing. A change of sound or mix restarts the segment where the movie is; a change of subtitles that `ffmpeg` already sends, or that the Mac reads from a file, switches in place. The headset keeps each file's last choice (by codec, language and title as well as id, so a remux still finds it) in its own storage, `media-choices`, with the policy and mix; `media-quality` keeps the quality.

## Status

On the UHD film: TrueHD 7.1 and English PGS 4 forced-only for an English reader, German PGS whole for a German one; switches restart in 0.5 to 1.2 s at the position. The page is drawn and tested on the host; not yet used in the headset.
