---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RMSQ49RY31P2RJJM5RW
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10c
tags:
  - control-api
  - decision
  - telemetry
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SN7C0XCPWEEPWKH4EH3
    label: constrains
    direction: to
title: "The live window: 10 minutes in memory, polled by sequence number"
created: 2026-11-24T06:14:52.825Z
updated: 2026-11-25T09:26:19.166Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RMS8ERSP5CP324R6NNE -->

## What it decides

The last 10 minutes of every track ([WINDOW\_MS](code:apps/openloopd/src/telemetry/live.rs#WINDOW_MS)), columnar, about 6 MB with a headset streaming. Rows of all tracks share one sequence: `Telemetry { since, series, max_points }` answers the rows after `since`, thinned to at most `max_points` per track (default 1000, at most 20,000) by keeping every n-th row counting back from the newest. `seq` is the next `since`; `gap` says rows were aged out or thinned, so the client replaces rather than appends ([docs/ARCHITECTURE.md § Live window](code:docs/ARCHITECTURE.md#L353-L360)).

## Why

"A poll copies only new rows, so 2 to 5 polls a second cost little"; the desktop app polls four times a second ([Telemetry.svelte POLL\_MS](code:apps/openloop-app/src/lib/Telemetry.svelte#POLL_MS)).

<!-- block 01M8636AV5AX24CPC4VEP5V865 -->

## Related

- [The Telemetry page: Layer Cake charts polled four times a second while visible](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SN7C0XCPWEEPWKH4EH3)
