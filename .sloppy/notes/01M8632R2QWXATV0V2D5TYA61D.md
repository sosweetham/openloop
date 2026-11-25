---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2QWXATV0V2D5TYA61D
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6d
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
title: "The headset finds the Mac by an ICMPv6 ping to ff02::1, so there is no Bonjour"
created: 2026-11-24T06:14:52.247Z
updated: 2026-11-25T09:26:18.429Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R2R49DJW9QTQ95WP4C1 -->

[apps/quest/src/route.rs#echo\_request](code:apps/quest/src/route.rs#echo_request)

<!-- block 01M8634NQQYXHMNTZ2WE1V1CZT -->

## What it decides

The headset sends an ICMPv6 echo request to the link's all-nodes group `ff02::1%<interface>` from an unprivileged ping socket; the link is point-to-point, so the one answer that is not the headset's own comes from the Mac's kernel ([echo\_request](code:apps/quest/src/route.rs#echo_request), [is\_mac](code:apps/quest/src/route.rs#is_mac)). `openloopd` sends nothing onto the link and only accepts TCP.

## Why

Apple's TN3179 exempts accepting TCP from Local Network Privacy, and that matters because `openloopd` is a launchd agent, which the daemon exemption does not cover. So there is no Bonjour, no responder and no Info.plist key ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L514-L519)).

## Fallbacks considered, in order

A Java `NetworkCallback` from a `classes.dex` if polling misses the network; a one-shot mDNS query to `ff02::fb` if ping sockets are blocked; last an `openloopd` responder or Bonjour advertisement, which as a launchd agent needs `NSLocalNetworkUsageDescription` and the user's consent ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L577-L582)).

<!-- block 01M8636AV3B6G7WZQZXJH2J493 -->

## Related

- [USB networking has not yet run on a headset: the first hardware check](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R44RSGCTEJYJ85756GC)
