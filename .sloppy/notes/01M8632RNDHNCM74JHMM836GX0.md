---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RNDHNCM74JHMM836GX0
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10d
tags:
  - format
  - invariant
  - security
  - telemetry
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
    label: constrains
    direction: to
title: Exports and bug-report dumps refuse any path that is not a fresh regular file outside the cache
created: 2026-11-24T06:14:52.845Z
updated: 2026-11-25T09:26:19.186Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RNDP0M4M152KSJAZY5H -->

## What it decides

`TelemetryExport` writes CSV (`t_ms,track,<series>`) or JSON (`"format": "openloop-telemetry", "version": 1`) row by row from the chunks, so a long range never sits in memory ([export.rs](code:apps/openloopd/src/telemetry/export.rs#L1-L8)). `TelemetryDump` writes a `.tar.gz` with ustar headers written by hand and gzip from `flate2`, "which `png` already brings in": manifest, status, settings, the last 8 MB of `openloopd.log`, recent app logs, session reports and telemetry ([dump.rs](code:apps/openloopd/src/telemetry/dump.rs), [docs/ARCHITECTURE.md § Requests](code:docs/ARCHITECTURE.md#L379-L392)).

## The path rules

Both refuse a path that is relative, has `..`, lacks the format's extension, is in a folder that does not exist, is anything but a regular file, or lies in the cache; they write `<path>.partial` and rename it into place. The desktop app passes only the path the person chose in a save panel (see the file-panel note under the desktop app).

<!-- block 01M8636AV57DF0YGZHZSCANBT5 -->

## Related

- [File panels open in Rust, so the webview has no file-system permission](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SKF7TYWVS5AM2JHEX0A)
