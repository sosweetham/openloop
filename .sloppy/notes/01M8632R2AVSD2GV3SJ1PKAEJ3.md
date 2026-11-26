---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2AVSD2GV3SJ1PKAEJ3
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6c
tags:
  - decision
  - openloopd
  - security
  - transport
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R44RSGCTEJYJ85756GC
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903RCJFJV261PRSWEBYR6F
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R44RSGCTEJYJ85756GC
    label: awaits
    direction: to
title: "On USB networking the Mac only listens, bound to its own link-local address, never [::]"
created: 2026-11-24T06:14:52.234Z
updated: 2026-11-25T09:26:18.389Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R2AGJ1SV18HEKSQ8Y37 -->

## What it decides

`openloopd` finds the interface whose USB device in the I/O Registry has Meta's `idVendor` 0x2833 ([ncm.rs](code:apps/openloopd/src/ncm.rs), [usb.rs META\_VENDOR](code:apps/openloopd/src/usb.rs#META_VENDOR)) and binds its own link-local address on it, `[fe80::…%enN]:47800`, never `[::]`. The interface comes and goes with the cable and the headset's consent, so the listener looks again every second and its accept thread never ends ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L509-L513)).

## Why

"Binding to that scoped address is the access control" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L511-L512)). `--ncm-interface` can name any interface (even `lo0`) without the Quest check; on a shared network such as Wi-Fi that lets anything on it take the headset's place, so `openloopd` warns for anything but loopback ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L548-L555)).

<!-- block 01M8636AV3N8MMQSP4FHBEHGBD -->

## Related

- [The headset protocol is unauthenticated: anything that reaches port 47800 can start registered apps](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJ67125K0RVKR07GQGS)
- [The headset finds the Mac by an ICMPv6 ping to ff02:\:1, so there is no Bonjour](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2QWXATV0V2D5TYA61D)
