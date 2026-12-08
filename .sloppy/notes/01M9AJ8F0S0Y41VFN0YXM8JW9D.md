---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M9AJ8F0S0Y41VFN0YXM8JW9D
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZDFXCE40HQRRMBHTMQS5M4
address: 1g10b
tags:
  - decision
  - quest
  - media
title: "The tone-map's curve is a table made on the CPU, peak by peak"
created: 2026-12-08T10:12:47.000Z
updated: 2026-12-08T10:12:47.000Z
---

<!-- block 01M9AJ8FZT5P3XV80AEVPJFN91 -->

[hdr::lut](code:apps/quest/src/hdr.rs#lut) · [Peak](code:apps/quest/src/hdr.rs#Peak) · [hdr10plus.rs](code:apps/quest/src/hdr10plus.rs) · [Tone](code:apps/quest/src/cinema.rs#Tone)

<!-- block 01M9AJ8G01K7JRK4GKY123Q8JC -->

## What it decides

The BT.2390 EETF is not evaluated in the shader. The CPU makes a 1024-entry table, indexed by the PQ signal of a pixel's brightest channel, holding the light it is shown at as a share of the display's white, and uploads it as an `R16F` texture only when the peak or the white changes. The shader looks it up once a tap. The peak is the smaller of MaxCLL and the mastering display's most where both are known, else either, else 1000 cd/m²; under HDR10+ it is each scene's brightest maxscl, read from the units' SEI on the movie's thread, taken at once on a jump of more than twice and eased to over 8 pictures otherwise.

<!-- block 01M9AJ8G0A34CD2TE3X5RQJJMN -->

## Why

The EETF's knee and Hermite spline are a dozen operations and two `pow`s per channel; done per tap of the tent they would cost more than the rest of the pass, and they depend only on two numbers that change a few times a minute. A table is exact at its entries, is tested on the host against BT.2100's reference points ([the tests](code:apps/quest/src/hdr.rs#the_eetf_keeps_the_mid_tones_and_rolls_the_highlights_off_to_the_display)), and the brightness setting only moves the white it is made for.
