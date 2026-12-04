---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8ZAE7CM5BJP661PBYMJHR99
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R0ZMSR38XBDZNN3Z2M1
address: 1d6j
tags:
  - decision
  - transport
  - security
  - quest
  - openloopd
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJ67125K0RVKR07GQGS
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2QWXATV0V2D5TYA61D
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q
    label: builds on
    direction: to
title: "Wi-Fi: iroh QUIC between keys, open only to paired headsets, carrying the USB protocol"
created: 2026-12-04T01:24:29.000Z
updated: 2026-12-04T01:24:29.000Z
---

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9A -->

[packages/rust/wifi/src/lib.rs](code:packages/rust/wifi/src/lib.rs) · [apps/openloopd/src/wifi.rs](code:apps/openloopd/src/wifi.rs) · [apps/quest/src/macs.rs](code:apps/quest/src/macs.rs) · [apps/quest/src/net.rs#Wifi](code:apps/quest/src/net.rs#Wifi)

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9B -->

## What it decides

Over Wi-Fi the headset and `openloopd` are two iroh nodes speaking QUIC on the local network, with no relay or discovery server (`presets::Minimal`). A link is one bidirectional QUIC stream carrying the same framed protocol as USB, which `openloopd` serves through the same `StreamLink` behind a `Transport` whose route is Wi-Fi ([docs/ARCHITECTURE.md § Wi-Fi](code:docs/ARCHITECTURE.md#L658-L703)).

Only paired keys link up: `openloopd` closes any other connection with code 403 straight after the handshake ([welcome](code:packages/rust/wifi/src/lib.rs#welcome)). A headset is paired by sending `PairWifi` over adb or USB networking, or by `openloopd wifi pair` at the computer ([Pairing](code:apps/openloopd/src/wifi.rs#Pairing)). `openloopd` listens on UDP 47801 and advertises over mDNS, the instance on port 47800 only; the headset dials Wi-Fi last, after USB networking and adb, and moves a Wi-Fi link onto USB networking as it does an adb one, which extends [the route order](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8634NRE9S5H1242T5NGZG1Q).

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9C -->

## Why

Asked for in these words: "make it so that the headset and the laptop connect over the iroh protocol and then openloop just serves the browser and streams the file over tcp or as iroh allows", for the media service and its file browser over Wi-Fi without the laptop rendering anything. A stream "over tcp or as iroh allows" is why a link is one reliable stream carrying the USB protocol unchanged.

Pairing is there because the headset protocol has no authentication of its own, which this project already counts as an exposure ([the headset protocol is unauthenticated](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJ67125K0RVKR07GQGS)) and warns against carrying over a shared network such as Wi-Fi ([README § Settings, `ncm_interface`](code:README.md#L394)); over Wi-Fi the media service would otherwise hand the wearer's files to anyone on the network. That note's "Pairing (R7) is not started" no longer holds for Wi-Fi; USB links stay unauthenticated.

<!-- block 01M8ZAE7CM5BJP661PBYMJHR9D -->

## Candidates

- **macOS Local Network Privacy.** Advertising over mDNS is what [the USB-networking finder avoided](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R2QWXATV0V2D5TYA61D): `openloopd` is a launchd agent, which the daemon exemption does not cover, so on macOS Wi-Fi likely needs the user's consent and an `NSLocalNetworkUsageDescription` the bare binary does not carry. Not yet checked on a Mac.
- **One reliable stream.** A lost packet holds up everything behind it in the stream; that suits browsing and media, not an app's stream at USB's latency. R5's datagrams, FEC and adaptive bitrate are the planned answer ([docs/ROADMAP.md](code:docs/ROADMAP.md#L10)).
- **Dialling Macs it does not know.** The headset dials advertising Macs it has not been paired with, so that their refusal lists it for `openloopd wifi pair`; on a network with several OpenLoop computers each sees its refusals.
- Neither end has run on a headset; `openloopd`'s side is tested with the fake headset bridged onto QUIC ([tests/wifi.rs](code:apps/openloopd/tests/wifi.rs)).
