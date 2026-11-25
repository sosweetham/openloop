---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R1W4TPWFVPWXGPH19NW
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6b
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
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
    label: constrains
    direction: to
title: "A pulled cable closes nothing, so both ends drop a link silent for 3 s"
created: 2026-11-24T06:14:52.220Z
updated: 2026-11-25T09:26:18.351Z
appearance:
  preview: 01M8632R15HN0XMGF2YXSVQ917
---

<!-- block 01M8632R1W6PPH7GNFGQ1FRPG3 -->

[apps/quest/src/net.rs#SILENCE](code:apps/quest/src/net.rs#SILENCE)

<!-- block 01M8632R1W2TYEDWJHFVA5YSXK -->

## What it decides

Both ends drop a link that has been silent for 3 s ([SILENCE](code:apps/quest/src/net.rs#SILENCE), [link.rs SILENCE\_TIMEOUT](code:packages/rust/stream/src/link.rs#SILENCE_TIMEOUT)); the Mac pings every 250 ms, so a link that quiet is gone. Each write on the headset's socket blocks at most 50 ms ([SEND\_STALL](code:apps/quest/src/net.rs#SEND_STALL)), and a send cut short shuts the socket, "since what follows a partial message would not frame" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L542-L547)).

## Why

Over USB networking a pulled cable closes nothing ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L542)); the hardware check expects both logs to drop the link within about 3 s of a pull ([first check table](code:docs/ARCHITECTURE.md#L574)).

<!-- block 01M8636AV3H9KA9HF557G93E0W -->

## Related

- [Known issue: the render thread sends under the link's writer lock](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S6XY5S7SZFCAT62H1W6)
