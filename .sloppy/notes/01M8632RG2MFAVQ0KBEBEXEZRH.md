---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RG2MFAVQ0KBEBEXEZRH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9f
tags:
  - app-library
  - decision
  - format
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
    label: constrains
    direction: to
title: "Library icons: 128 × 128 RGBA, decoded in-process, other formats through sips"
created: 2026-11-24T06:14:52.674Z
updated: 2026-11-25T09:26:19.010Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RG3WDQSQ9V4V91MM3Y6 -->

## What it decides

An icon reaches the headset as 128 × 128 straight-alpha RGBA8, scaled to fit, centred on transparency, averaging covered pixels weighted by alpha ([icon.rs](code:apps/openloopd/src/icon.rs)). It comes from `--icon` (PNG, JPEG, ICNS, SVG…) or a bundle's `CFBundleIconFile`, then `CFBundleIconName`, as an `.icns` in `Contents/Resources` — an icon only in an asset catalog is not found ([docs/ARCHITECTURE.md § Icons](code:docs/ARCHITECTURE.md#L241-L250)). With none, the headset draws a lettered tile.

## Why sips

A PNG is decoded with the `png` crate; anything else is first converted by macOS's own `sips -s format png --resampleHeightWidthMax 128`, "which reads every format ImageIO does without linking ImageIO" into `openloopd` ([icon.rs header](code:apps/openloopd/src/icon.rs#L1-L5)).

Icons travel on the video lane so they never delay poses or clock pings (see the library messages note under the protocol).

<!-- block 01M8636AV4G68P3J3BR2G50V8J -->

## Related

- [Library messages: kinds 15–19, icons on the video lane](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S11N25M1CZT2H79F40K)
