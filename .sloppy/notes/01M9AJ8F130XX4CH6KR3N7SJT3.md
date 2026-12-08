---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ8F130XX4CH6KR3N7SJT3
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZDFXCE40HQRRMBHTMQS5M4
address: 1g10c
tags:
  - decision
  - openloopd
  - media
title: "Auto quality is decided on the Mac, from what the headset reports"
created: 2026-12-08T10:12:47.000Z
updated: 2026-12-08T10:12:47.000Z
---

<!-- block 01M9AJ8FZWBZP8QTMVQ3E6YK5C -->

[apps/openloopd/src/media/quality.rs](code:apps/openloopd/src/media/quality.rs) · [Cinema::health](code:apps/quest/src/cinema.rs#health) · [menu/quality.rs](code:apps/quest/src/menu/quality.rs)

<!-- block 01M9AJ8G03W68KA5QPCTC7JQ7D -->

## What it decides

The headset reports how its pictures fared (`MediaHealth`, about once a second) and asks only for what the wearer chose (`SetMediaQuality`); whether to go down or up a rung under Auto is decided by the Mac, which also sees how long its sends wait and whether its own encoder keeps up. It goes down a rung after two bad windows of four reports, two on a severe one, up after 30 s good with headroom on the link, undoes an upgrade that goes bad within 20 s and backs off from trying it again, 5 min doubling to 40.

<!-- block 01M9AJ8G05W2PZ5J65RNBPX5VX -->

## Why

Only the Mac knows all three causes of a stall: the link (its sends wait), its own transcoder (behind its lead) and the headset (pictures passed and late, starvation). Deciding on the headset would need the Mac's side sent back, and two places choosing a rung could fight. The headset's part stays small and testable on the host: count, report, and draw what it is told in `VideoInfo`.
