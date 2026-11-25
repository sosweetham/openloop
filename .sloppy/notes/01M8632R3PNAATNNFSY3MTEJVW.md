---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R3PNAATNNFSY3MTEJVW
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6f
tags:
  - decision
  - quest
  - transport
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
    label: constrains
    direction: to
title: The USB-networking request is made once per ready session and given back after 30 s
created: 2026-11-24T06:14:52.278Z
updated: 2026-11-25T09:26:18.470Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R3QW36719D3XJERTD3Y -->

## What it decides

The app requests a network with `TRANSPORT_USB`, removing `NET_CAPABILITY_INTERNET` and `NET_CAPABILITY_TRUSTED` (Meta's documented USB networking for Horizon OS apps); the headset asks its user once, only while the app is in front ([usbnet.rs](code:apps/quest/src/usbnet.rs#L1-L4), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L502-L508)). The request is made once each time the session becomes ready and held while the app runs; if it has brought neither a network nor a link in 30 s ([GIVE\_UP](code:apps/quest/src/route.rs#GIVE_UP)) it is given back, "in case holding it is what keeps the headset off the Mac" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L531-L541)).

JNI calls a plain `ConnectivityManager.NetworkCallback` and polls `getAllNetworks`, so no Java is needed; everything runs on its own thread and the render thread only stores the session's focus in atomics.
