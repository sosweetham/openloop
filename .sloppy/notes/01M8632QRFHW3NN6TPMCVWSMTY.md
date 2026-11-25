---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QRFHW3NN6TPMCVWSMTY
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b5
tags:
  - decision
  - ipc
  - runtime
  - video
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: constrains
    direction: to
title: "Swapchain images are Private-storage textures, never IOSurface"
created: 2026-11-24T06:14:51.919Z
updated: 2026-11-25T09:26:17.654Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QRFH5Q00DYF3SSANZ0C -->

## What it decides

Swapchain images are private GPU textures on the session's device, each created with `PixelFormatView` so the compositor can read raw bytes ([swapchain.rs](code:packages/rust/runtime/src/swapchain.rs#L1-L2)). In R2 S3 `openloopd` allocates them with `newSharedTextureWithDescriptor:` and hands them over as `MTLSharedTextureHandle` ([OpenLoopIPC.m](code:packages/rust/ipc/objc/OpenLoopIPC.m#L37-L45)).

## Why

IOSurface-backed textures cannot be arrays, mipmapped or depth — and Godot renders multiview into two-layer arrays — while `XR_KHR_metal_enable` requires Private storage. A shared texture only works on the GPU that made it, so the runtime hands the app `openloopd`'s device, matched by `registryID` ([docs/ARCHITECTURE.md § GPU](code:docs/ARCHITECTURE.md#L79-L87)).

<!-- block 01M8636AV2F6JVQG6YZ59PEQ2M -->

## Related

- [Downscale with Lanczos-3 in gamma-encoded R'G'B', two compute passes, straight to 4\:2\:0](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RWH11X0VA8BQNH450YD)
