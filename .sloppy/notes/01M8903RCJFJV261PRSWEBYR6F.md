---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6i
tags:
  - openloopd
  - transport
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: uses
    direction: to
title: "openloopd's USB-networking finder: the Quest's CDC-NCM interface and the Mac's link-local address"
created: 2026-11-25T09:20:42.898Z
updated: 2026-11-25T09:26:16.723Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M890DFJY1WV2C8A79CTCTSCV -->

[apps/openloopd/src/ncm.rs](code:apps/openloopd/src/ncm.rs)

<!-- block 01M8903RCKJBV5F9JVBYRZYB1F -->

## What it is

Finds the Mac's end of the headset's USB network: the interface macOS's CDC-NCM driver makes for a Quest that asked for USB networking, and this Mac's link-local address on it ([ncm.rs header](code:apps/openloopd/src/ncm.rs#L1-L4)). A Quest is told from other USB Ethernet by the `idVendor` of the USB device under the interface in the I/O Registry, read by [usb.rs](code:apps/openloopd/src/usb.rs); the I/O Registry is asked only when the set of interfaces changes ([QuestInterfaces](code:apps/openloopd/src/ncm.rs#L76)).

<!-- block 01M890DFK2638SPQF1PMH1QAN8 -->

## What it talks to

- used by [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for the Quests on USB that Status merges; finding the Quest's USB-networking interface ([control.rs\:34](code:apps/openloopd/src/control.rs#L34), [main.rs\:72](code:apps/openloopd/src/main.rs#L72))
- uses [Stream link and transports](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1) for the interface types the USB-networking listener binds ([ncm.rs\:14](code:apps/openloopd/src/ncm.rs#L14))
