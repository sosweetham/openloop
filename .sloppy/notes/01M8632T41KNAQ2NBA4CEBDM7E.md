---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632T41KNAQ2NBA4CEBDM7E
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4XKY084MSMJ3NQM17Q
address: 1j3
tags:
  - open-question
  - roadmap
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: constrains
    direction: to
title: "Cross-platform direction: what a new host must replace, and what it keeps"
created: 2026-11-24T06:14:54.337Z
updated: 2026-11-25T09:26:20.371Z
appearance:
  ring_weight: hairline
  ring_style: open
  preview: 01M8632T1CMM2M8SNVKZZ9K8Z3
---

<!-- block 01M8632T42QAEQE1FF3FKBQJT0 -->

[README.md#L644-L665](code:README.md#L644-L665)

<!-- block 01M8632T42WQG4Z3EXSCD64B8Y -->

## The plan

OpenLoop is meant to become a cross-platform OpenXR framework: runtimes for several hosts and clients for several headsets, speaking one protocol. None of it has started and none has a date ([README § Direction](code:README.md#L644-L665)).

The macOS-specific parts a new host replaces: the Metal graphics binding, NSXPC and shared memory between runtime and `openloopd`, the Metal compositor, VideoToolbox, Core Audio capture and launchd. It keeps the wire protocol, the stream core, the audio playout and the clients — which is why those are separate crates ([README § What OpenLoop is](code:README.md#L38-L40)). The control API already anticipates a named pipe on Windows ([control lib.rs](code:packages/rust/control/src/lib.rs#L8-L11)), and the telemetry cache falls back to `$XDG_CACHE_HOME` off macOS ([telemetry\_dir](code:packages/rust/control/src/lib.rs#telemetry_dir)).

<!-- block 01M8636AV82QVWK4KNEQ55RMZC -->

## Related

- [The Mac never assumes a headset: the client's device profile configures it](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S0712190K7Q836X8CFG)
