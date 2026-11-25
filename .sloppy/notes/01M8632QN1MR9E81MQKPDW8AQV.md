---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QN1MR9E81MQKPDW8AQV
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QM5GMEB83Z48NKKDXEF
address: 1a2
tags:
  - rules
title: Comments say only what the code cannot
created: 2026-11-24T06:14:51.809Z
updated: 2026-11-24T06:16:16.204Z
appearance:
  preview: 01M8632QMCG4HAG9CGZ4BG534E
---

<!-- block 01M8632QN2M9683CBCM3PXGXRG -->

[AI.md#L78-L91](code:AI.md#L78-L91)

<!-- block 01M8632QN2YDFJWPKZ7N9ZZF2H -->

## The rule

Names, types and small functions carry the meaning; a comment says only a why the code cannot show — a platform bug and its workaround, an invariant the caller must uphold, an OpenXR spec clause (cite the section or VUID), a safety argument for `unsafe`, a `TODO` with an owner. A comment never describes history ("The diff owns the history") and never restates the next line. A module header is a few lines: what it is, and the doc of record in `docs/` ([AI.md § Comments](code:AI.md#L78-L91)).

## Why

"A comment that restates them is a second copy of the truth that no compiler checks, and it rots" ([AI.md § Comments](code:AI.md#L80-L82)). The module headers throughout the tree follow it, e.g. [audiotap/src/latch.rs](code:packages/rust/audiotap/src/latch.rs) and [quest/src/render.rs](code:apps/quest/src/render.rs).
