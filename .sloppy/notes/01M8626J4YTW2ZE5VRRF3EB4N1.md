---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4YTW2ZE5VRRF3EB4N1
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR
address: 1i3
tags:
  - decision
  - runtime
  - test-gate
  - testing
title: Stock Godot with no OpenLoop-specific code is the acceptance test
created: 2026-11-24T05:59:28.670Z
updated: 2026-11-24T06:16:17.025Z
appearance:
  preview: 01M8632SZZFFBJEJCSG92PQY3N
---

<!-- block 01M8626J4YHCZMFYQXD1A23M7H -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR]]

<!-- block 01M8632SYP76ZYDXTTZRAMR2PD -->

## What it decides

[examples/godot/hello](code:examples/godot/hello) is stock Godot 4.7 with OpenXR enabled and nothing OpenLoop-specific; it is "the acceptance test". A Godot project of its own works if it enables OpenXR (`xr/openxr/enabled`) and XR shaders (`xr/shaders/enabled`) and uses the Metal driver on macOS, as the example's [project.godot](code:examples/godot/hello/project.godot) does ([README § Run an OpenXR app](code:README.md#L327-L337)).

## Why

OpenLoop is meant to be invisible to apps: "a Godot 4.7 project with OpenXR enabled runs with no OpenLoop-specific code" ([README § What works today](code:README.md#L103-L104)). Every R2 stage must keep `hello_xr` and this example streaming in the headset ([docs/ROADMAP.md § R2 stages](code:docs/ROADMAP.md#L14-L17)).

<!-- block 01M8626J4ZFTFRYV7DKJMN1XKQ -->

## The folder

[examples](code:examples)

<!-- block 01M8636AV77454ZN4WG3E4ANG1 -->

## Related

- [OpenLoop is not installed system-wide: apps get it through XR_RUNTIME_JSON](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QPGSTQFKSM1FR66J8Q1)
