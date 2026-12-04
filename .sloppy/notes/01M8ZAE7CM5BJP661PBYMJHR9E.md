---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZAE7CM5BJP661PBYMJHR9E
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d14
tags:
  - decision
  - invariant
  - security
  - openloopd
title: "The media service only ever reads the wearer's media"
created: 2026-12-04T01:24:29.000Z
updated: 2026-12-04T01:24:29.000Z
---

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9F -->

[apps/openloopd/src/media/places.rs#open](code:apps/openloopd/src/media/places.rs#open) · [apps/openloopd/src/media/tools.rs](code:apps/openloopd/src/media/tools.rs) · [apps/openloopd/src/media/picture.rs](code:apps/openloopd/src/media/picture.rs)

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9G -->

## What it decides

Every file the media service touches is opened read-only and close-on-exec, and on Linux a drive's without updating its access time ([open](code:apps/openloopd/src/media/places.rs#open)). The kernel lets only a file's owner ask that, so a drive's file of another owner is not opened at all, while the home folder's few such files are opened plainly and a read can move their access times. `ffprobe` and `ffmpeg` get a file only as their standard input with `-protocol_whitelist fd`, so nothing inside a file can lead them to another path ([tools.rs](code:apps/openloopd/src/media/tools.rs)). Pictures made of the media go to OpenLoop's own cache, never beside the media ([picture.rs](code:apps/openloopd/src/media/picture.rs)). Hidden entries and any path outside the places are refused. [tests/media.rs](code:apps/openloopd/tests/media.rs) holds it: every file's times, access times included where reads move them, and the tree's contents are the same after browsing, picturing and playing as before ([docs/ARCHITECTURE.md § Media](code:docs/ARCHITECTURE.md#L483-L520)).

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9H -->

## Why

Asked for, about the wearer's external drive: "be precautios you only have permission to read anything on the external device, you may not write/update/delete anything". Access times are kept too, since updating one is a write to the drive.

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9J -->

## Candidates

- macOS has no `O_NOATIME`, so reads there may move access times; the test does not compare them on macOS.
