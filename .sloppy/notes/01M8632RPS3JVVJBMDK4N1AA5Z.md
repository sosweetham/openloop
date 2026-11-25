---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RPS3JVVJBMDK4N1AA5Z
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10f
tags:
  - format
  - protocol
  - quest
  - telemetry
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5B0G7E9FWMHTXAB2XR
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
    label: constrains
    direction: to
title: "ClientStats: the headset's own numbers, once a second, fields only appended"
created: 2026-11-24T06:14:52.889Z
updated: 2026-11-25T09:26:19.291Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RPSQNDEJT9GQ9SFHPZZ -->

## What it decides

The headset's numbers come in `ClientStats` (kind 20, client to Mac, about once a second): frames received, decoded, displayed, skipped and late; decode time; the decoder's deepest queue; frames missed; audio played, late, lost, dropouts and AAudio underruns; battery, charging and thermal status; the route ([ClientStats](code:packages/rust/protocol/src/message.rs#ClientStats), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L323-L335)).

## Why it costs the headset nothing on hot paths

The network, decoder and render threads only bump atomics ([stats.rs](code:apps/quest/src/stats.rs#L1-L3)); a stats thread of its own reads battery and temperature through JNI every 10 s ([device.rs](code:apps/quest/src/device.rs)) and writes the report under the link's writer lock, like a pong.

## Compatibility

Fields are only appended: an older Mac skips it, an older client never sends it and its rows are simply absent. Its mean lateness is what the display latency is learnt from (see the stream's display-latency note).

<!-- block 01M8636AV53077MVKV7KRR40RP -->

## Related

- [Display latency is learnt from the headset: half its lateness, within 10 to 150 ms](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RS63D24K5N3PKZRNQ26)
