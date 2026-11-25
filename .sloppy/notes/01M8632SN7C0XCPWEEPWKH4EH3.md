---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SN7C0XCPWEEPWKH4EH3
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
address: 1h5
tags:
  - decision
  - desktop-app
  - telemetry
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
    label: uses
    direction: to
title: "The Telemetry page: Layer Cake charts polled four times a second while visible"
created: 2026-11-24T06:14:53.863Z
updated: 2026-11-25T09:26:16.995Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632SN7E5F0NFA817PRAQBC -->

## What it decides

The page charts `openloopd`'s telemetry live, four times a second while the page and the window show ([POLL\_MS](code:apps/openloop-app/src/lib/Telemetry.svelte#POLL_MS)): link, video, headset, audio, tracking and pose. Each chart ([Chart.svelte](code:apps/openloop-app/src/lib/Chart.svelte)) reads out the newest value and the window's min, mean and max, shows exact values under the pointer, leaves a gap where there was no value, and hides a series when its name is clicked; the window is 30 s, 2 minutes or the whole 10 minutes, and Pause holds it ([README](code:README.md#L455-L471)).

Under the charts, [TelemetryStorage.svelte](code:apps/openloop-app/src/lib/TelemetryStorage.svelte) shows what is kept on disk and sets the cap (applies at once), exports CSV or JSON, saves a bug report and deletes the cache after asking.

## Why Layer Cake

It lays out the charts with five D3 packages for scales, all ISC ([THIRD\_PARTY\_NOTICES.md](code:THIRD_PARTY_NOTICES.md#L8-L16)). The page polls by sequence number so each poll copies only new rows (see the live-window note).

<!-- block 01M8634NTC5EVB8ZJ917JDYT1Q -->

## What it looks like

![The Telemetry page's Link charts (round trip, throughput per lane, waiting for the link) against the mock's synthetic telemetry, from a build whose sidebar still had a separate Apps page](media/01M8632SP2NX84Z69D9MYYA12Q.png)

<!-- block 01M8636AV7893AK0ZJRP36PJ3W -->

## Related

- [The live window: 10 minutes in memory, polled by sequence number](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RMSQ49RY31P2RJJM5RW)
- [Telemetry: hot paths only bump relaxed atomics; one thread samples](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS)

<!-- block 01M890DFK3RTHV7SV79DPKWKBZ -->

## What it talks to

- uses [Desktop app (Tauri side)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH) for telemetry, its catalogue, usage, dump and clear ([feed.svelte.ts\:111](code:apps/openloop-app/src/lib/feed.svelte.ts#L111), [feed.svelte.ts\:146-150](code:apps/openloop-app/src/lib/feed.svelte.ts#L146-L150))
- used by [Desktop app window (Svelte)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH) for the Telemetry page ([App.svelte\:20](code:apps/openloop-app/src/App.svelte#L20))
