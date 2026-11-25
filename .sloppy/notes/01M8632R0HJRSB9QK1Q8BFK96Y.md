---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0HJRSB9QK1Q8BFK96Y
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d5
tags:
  - invariant
  - openloopd
  - testing
  - transport
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: constrains
    direction: to
title: "Off port 47800, openloopd leaves adb, USB networking and the I/O Registry alone"
created: 2026-11-24T06:14:52.177Z
updated: 2026-11-25T09:26:18.273Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R0HFPJTSDHJS6P90SAC -->

[packages/rust/stream/src/link.rs#usb\_port](code:packages/rust/stream/src/link.rs#usb_port)

<!-- block 01M8634NPBFWTRK83KM0M88SG8 -->

## The invariant

`OPENLOOP_USB_PORT` moves the Mac's listeners off 47800 (`0`: any free port) ([usb\_port](code:packages/rust/stream/src/link.rs#usb_port)); adb and USB networking are then left alone, and an instance on any other port reads no USB and asks no adb server ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L499-L500), [§ Status](code:docs/ARCHITECTURE.md#L145-L146)). It also writes no `latency.json` unless `OPENLOOP_LATENCY` is set.

## Why

"As a test instance must": it is how `cargo test` and `scripts/e2e.sh` stay away from a real headset and the installed `openloopd` ([docs/ARCHITECTURE.md § Testing](code:docs/ARCHITECTURE.md#L699-L705)).

<!-- block 01M8636AV33V0775FH89G2882E -->

## Related

- [Testing: cargo test never touches a headset; e2e runs hello\_xr against a fake one](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J52SYJDS9VSH0GP2CNR)
