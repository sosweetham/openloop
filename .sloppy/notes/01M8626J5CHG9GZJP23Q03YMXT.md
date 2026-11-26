---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1b
tags:
  - overview
  - runtime
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J57P1T6JRXYGBJ9EKTN
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: sends to
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWPX60A4CCEG15YSNKP
    label: writes
    direction: to
title: "The runtime: the OpenXR API inside the app's process"
created: 2026-11-24T05:59:28.684Z
updated: 2026-11-25T09:26:15.665Z
appearance:
  mark_radius: large
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8626J5CMWFE4NPJKQV1XB40 -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8634NTC1BGQ4PFKW2MB8HZR -->

## What it is

`libopenloop_runtime.dylib` is what the Khronos loader loads, through a runtime manifest, into every OpenXR app: instance, system, session state machine, reference spaces, actions, Metal swapchains and the frame loop ([runtime/src/lib.rs](code:packages/rust/runtime/src/lib.rs), [README § What works today](code:README.md#L73-L79)). It reaches the headset only through `openloopd` ([link.rs](code:packages/rust/runtime/src/link.rs)); until R2 S3 it also composites and encodes in the app's process ([frame.rs](code:packages/rust/runtime/src/frame.rs)).

It is not a conformant OpenXR implementation and has not been run through the conformance tests ([README § What works today](code:README.md#L75-L79)).

<!-- block 01M8626J5CQ9E8Z34RTD7NMHPX -->

## The folder

[packages/rust/runtime](code:packages/rust/runtime)

<!-- block 01M8626J5D26A096D6RPEX94M3 -->

## Start here

- [src/lib.rs](code:packages/rust/runtime/src/lib.rs)
- [Cargo.toml](code:packages/rust/runtime/Cargo.toml)

<!-- block 01M890DFJYPZCZZ96DX992RGFJ -->

## What it talks to

- uses [openloop-ipc (runtime <-> openloopd)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E) for the NSXPC client and the session region it shares with openloopd; the NSXPC client, the session region and its producers ([Cargo.toml\:17](code:packages/rust/runtime/Cargo.toml#L17), [link.rs\:9-11](code:packages/rust/runtime/src/link.rs#L9-L11), [link.rs\:9](code:packages/rust/runtime/src/link.rs#L9))
- uses [openloop-openxr-abi](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J57P1T6JRXYGBJ9EKTN) for the OpenXR C types its entry points are written against ([Cargo.toml\:18](code:packages/rust/runtime/Cargo.toml#L18), [ffi.rs\:4](code:packages/rust/runtime/src/ffi.rs#L4))
- uses [openloop-protocol (stream protocol)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR) for the device profile, haptics and messages it exchanges with the headset ([Cargo.toml\:19](code:packages/rust/runtime/Cargo.toml#L19), [link.rs\:13](code:packages/rust/runtime/src/link.rs#L13))
- uses [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for pose prediction and the video settings ([Cargo.toml\:20](code:packages/rust/runtime/Cargo.toml#L20), [session.rs\:16](code:packages/rust/runtime/src/session.rs#L16))
- sends to [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for setup over openloopd's Mach service (NSXPC) at xrCreateInstance ([link.rs\:202](code:packages/rust/runtime/src/link.rs#L202), [main.rs\:60](code:apps/openloopd/src/main.rs#L60))
- uses [Metal compositor](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZVWZ13V9JGXE14D36Z5) for composing the eye images on the in-process path ([frame.rs\:15](code:packages/rust/runtime/src/frame.rs#L15))
- uses [VideoToolbox encoder](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8906ZXCECZMKS4828XN1QZH) for encoding on the in-process path ([frame.rs\:16](code:packages/rust/runtime/src/frame.rs#L16))
- written by [openloop-openxr-gen](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J58J4WCG34M8DQ2ZTKM) for src/generated.rs, the dispatch table ([openxr-abi.sh\:28-32](code:scripts/openxr-abi.sh#L28-L32), [main.rs\:73](code:packages/rust/openxr-gen/src/main.rs#L73))
- used by [openloop-e2e](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR) for the runtime hello\_xr loads, named to the loader by a manifest in `XR_RUNTIME_JSON` so nothing is installed ([harness.rs\:36-42](code:packages/rust/e2e/src/harness.rs#L36-L42))
