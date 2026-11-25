---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T2WDRR1VDCDXV365K2R
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4XKY084MSMJ3NQM17Q
address: 1j2
tags:
  - open-question
  - roadmap
title: "Tested on one Mac and one Quest 3: other hardware is the open question"
created: 2026-11-24T06:14:54.300Z
updated: 2026-11-24T06:16:49.995Z
appearance:
  ring_weight: hairline
  ring_style: open
  preview: 01M8632T1CMM2M8SNVKZZ9K8Z3
---

<!-- block 01M8632T2XB8PDWSBMG99V4V53 -->

[README.md#L137-L158](code:README.md#L137-L158)

<!-- block 01M8632T2Y9J8ZY0WYR1M2JKMX -->

## The question

Everything has run on one setup: a MacBook Pro M3 Max (30-core GPU), macOS 27.0.1, a Quest 3 over USB-C, with `hello_xr`, the Godot example and Kenbu ([README § Platforms and tested hardware](code:README.md#L137-L158)). Untested: other Apple-silicon Macs and macOS 14.4+, Intel Macs, Quest 2/Pro/3S (declared by the app), other Metal OpenXR apps. Planned, not started: Wi-Fi, Linux and Windows hosts, a Linux client for Steam Frame, an Apple Vision Pro client.

## What hangs on it

The encoded stream's size comes from an encoder speed measured on the M3 Max, so other media engines matter most ([README § Help wanted](code:README.md#L160-L186)). [CONTRIBUTING.md](code:CONTRIBUTING.md) says what to put in a hardware report; a port should open an issue first so the design is agreed before the code.

<!-- block 01M8636AV7R83591SZKWV7ZK1D -->

## Related

- [The encoded eye is the largest that keeps p95 encode inside one frame period](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RVT6NWP5PN7ZZB6R9W0)
