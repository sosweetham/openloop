---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SKF7TYWVS5AM2JHEX0A
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
address: 1h3
tags:
  - decision
  - desktop-app
  - security
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
    label: constrains
    direction: to
title: "File panels open in Rust, so the webview has no file-system permission"
created: 2026-11-24T06:14:53.807Z
updated: 2026-11-25T09:26:20.095Z
appearance:
  preview: 01M8632QY1WXHB8KF15V7FHYZ8
---

<!-- block 01M8632SKGJJN87VH4ZDRADFYX -->

## What it decides

The open panels the library form uses and the save panels for telemetry exports and bug reports run in Rust rather than through the dialog plugin's own commands, "so the window is granted no file access of its own: it gets back the one path the person chose, and openloopd writes it" ([pick.rs](code:apps/openloop-app/src-tauri/src/pick.rs#L1-L4), [capabilities/default.json](code:apps/openloop-app/src-tauri/capabilities/default.json), [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L282-L284)). The library's icon RGBA becomes a PNG data URL in Rust, cached per registration.

<!-- block 01M8636AV7S7WF19B38WC491KY -->

## Related

- [Exports and bug-report dumps refuse any path that is not a fresh regular file outside the cache](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RNDHNCM74JHMM836GX0)
