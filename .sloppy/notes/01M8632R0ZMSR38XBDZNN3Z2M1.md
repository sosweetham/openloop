---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d6
tags:
  - decision
  - openloopd
  - overview
  - transport
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: implements
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RB3SKRH33HNSM1KPB1Y
    label: constrains
    direction: to
title: "Transports: one TCP stream to port 47800, over USB networking or an adb reverse tunnel"
created: 2026-11-24T06:14:52.191Z
updated: 2026-11-25T09:26:18.295Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R0ZPSQTQV75GA11MBZF -->

## What it decides

Today USB is one TCP stream to port 47800 ([USB\_PORT](code:packages/rust/protocol/src/lib.rs#USB_PORT)), over USB networking (CDC-NCM) or through `adb reverse` to `127.0.0.1:47800`. USB is lossless, so it needs no FEC and carries a higher bitrate; Wi-Fi (UDP with FEC, selective retransmit, adaptive bitrate, Bonjour) is planned as another `Transport` ([docs/ARCHITECTURE.md § Transports](code:docs/ARCHITECTURE.md#L472-L500), [link.rs](code:packages/rust/stream/src/link.rs#L1-L5)).

## The adb tunnel

`openloopd` keeps `adb reverse tcp:47800` up while a headset is attached: the adb server pushes the device list (`host:track-devices-l`), so nothing polls while none is, and the reverse is re-checked every few seconds "because Android drops it whenever USB or adb resets"; with no adb server it starts one ([adb.rs](code:apps/openloopd/src/adb.rs#L1-L10)).

<!-- block 01M8636AV32ESSG1C461GPHKPD -->

## Related

- [Messages go whole, so priority works only between messages](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NQ2FMB73SBQW941Y4S3)
- [The headset picks the route: USB networking when it connects, adb as the fallback](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q)
- \[On USB networking the Mac only listens, bound to its own link-local address, never \[::\]\](sloppy:did:syr\:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2AVSD2GV3SJ1PKAEJ3)

<!-- block 01M890DFK38ZHX6AA9WXV9AWDY -->

## What it talks to

- used by [openloopd USB networking](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F) for the interface types the USB-networking listener binds ([ncm.rs\:14](code:apps/openloopd/src/ncm.rs#L14))
- used by [openloop-stream](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5DJNP0THS5DW2SSBWN) for its connection and transports ([headset.rs\:13](code:packages/rust/stream/src/headset.rs#L13))
- implements [openloop-protocol (stream protocol)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR) for the TCP framing on port 47800 ([link.rs\:16](code:packages/rust/stream/src/link.rs#L16), [link.rs\:191](code:packages/rust/stream/src/link.rs#L191))
- used by [Quest client](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57) for reaching the Mac on port 47800, over USB networking once it is up and otherwise through `adb reverse` ([net.rs\:1-3](code:apps/quest/src/net.rs#L1-L3), [net.rs\:17](code:apps/quest/src/net.rs#L17), [route.rs\:1-3](code:apps/quest/src/route.rs#L1-L3))
