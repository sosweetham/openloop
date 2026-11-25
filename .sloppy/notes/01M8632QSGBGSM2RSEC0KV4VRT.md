---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QSGBGSM2RSEC0KV4VRT
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b7
tags:
  - decision
  - protocol
  - runtime
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN
    label: constrains
    direction: to
title: "The one XrSystem is shaped by the connected headset's profile"
created: 2026-11-24T06:14:51.952Z
updated: 2026-11-25T09:26:17.766Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QSGVX8390K8HKYTW8D5 -->

## What it decides

The runtime exposes one system: a head-mounted display shaped by the connected headset's device profile, or by Quest 3 defaults until one connects ([system.rs](code:packages/rust/runtime/src/system.rs#L1-L2)). `xrEnumerateViewConfigurationViews` recommends the headset's eye size times the render scale ([video.rs render\_eye](code:packages/rust/stream/src/video.rs#render_eye)).

This is the runtime's half of "the Mac side never assumes a headset" (see the device-profile note under the protocol).

<!-- block 01M8636AV2ZDAGBYDEK68MKHMW -->

## Related

- [The Mac never assumes a headset: the client's device profile configures it](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S0712190K7Q836X8CFG)
- [Apps render each eye at 1.4 × the headset's size: supersampling antialiases](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RTYHCRDV79DN8KP41TV)
