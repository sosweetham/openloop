---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QWB4A307CGG2NKVQDHR
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J55H2VH7KDK8X2GS61E
address: 1c2
tags:
  - decision
  - invariant
  - ipc
  - real-time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: feeds
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH
    label: feeds
    direction: to
title: "Wait-free multi-slot records, not a seqlock or a triple buffer"
created: 2026-11-24T06:14:52.043Z
updated: 2026-11-25T09:26:17.867Z
appearance:
  preview: 01M8632QVPB8HHNW8QA5S2SQAP
---

<!-- block 01M8632QWBFAY2ZZXB6239DMH9 -->

## What it decides

What real-time threads read — headset profile, tracking, clock mapping, frame timing, focus, recenter and keyframe-request counters — is published in wait-free multi-slot records: the writer fills a ring of seqlocked slots and never touches the one it published last, so a read succeeds on its first copy unless the writer publishes N−1 more values during it ([snapshot.rs](code:packages/rust/ipc/src/snapshot.rs#Snapshots), [records.rs](code:packages/rust/ipc/src/records.rs)).

## Rejected

A plain seqlock reader can stall for as long as its writer keeps writing, and a classic triple buffer allows only one reader, where these records have readers in both processes ([docs/ARCHITECTURE.md § Data plane](code:docs/ARCHITECTURE.md#L68-L73)).

The accessors validate rather than assume, since each side reads the other's bytes as untrusted ([records.rs](code:packages/rust/ipc/src/records.rs#L1-L3)).

<!-- block 01M8636AV817AKR6TVJBQNZNJ1 -->

## Related

- [A real-time thread never allocates, locks or blocks](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QMKE9AR1FJQ478RFY9N)
