---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QXFH6WV5YYZV2C38M5S
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c5
tags:
  - decision
  - ipc
  - real-time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: constrains
    direction: to
title: "Waiting threads sleep on a shared word: os_sync_wait_on_address, so macOS 14.4+"
created: 2026-11-24T06:14:52.079Z
updated: 2026-11-25T09:26:17.997Z
appearance:
  preview: 01M8632QVPB8HHNW8QA5S2SQAP
---

<!-- block 01M8632QXFVZSD73BAP1C8KH7A -->

## What it decides

A waiting thread sleeps on a word in the region with `os_sync_wait_on_address` (shared), and waking it never blocks the writer ([doorbell.rs](code:packages/rust/ipc/src/doorbell.rs#Doorbell), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L76-L77)).

## Consequence

OpenLoop cannot run on a macOS older than 14.4, which lacks `os_sync_wait_on_address` ([README § Requirements](code:README.md#L192-L194)). The audio capture ring waits the same way ([audiotap ring.rs](code:packages/rust/audiotap/src/ring.rs)).
