---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RAGNFX0TSMJED6AJ7YY
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
address: 1d8c
tags:
  - control-api
  - decision
  - transport
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F
    label: constrains
    direction: to
title: "Status merges headsets from USB, adb and the USB network by serial"
created: 2026-11-24T06:14:52.496Z
updated: 2026-11-25T09:26:18.950Z
appearance:
  preview: 01M8632R93NM1XB65H8WBN33K9
---

<!-- block 01M8632RAHPNQB11FQWW8GTQM3 -->

## What it decides

Headsets merge the Quests on USB (Meta's `idVendor` in the I/O Registry, with product name and serial, [usb.rs](code:apps/openloopd/src/usb.rs)), adb's devices from `host:track-devices-l` (state, model, whether the tunnel is in place; matched to USB by serial, which is also adb's) and the USB network's interface (matched by the serial of the USB device under it) ([docs/ARCHITECTURE.md § Status](code:docs/ARCHITECTURE.md#L139-L146)).

## Known limit

The link does not say which device it came from: over USB networking it is the headset the network is on; over adb it is the only tunnelled headset, else the only headset, else none is marked ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L143-L145)).
