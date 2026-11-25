---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1h
tags:
  - decision
  - desktop-app
  - overview
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: uses
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: sends to
    direction: to
title: "The desktop app: Tauri and Svelte, so it can follow OpenLoop to other hosts"
created: 2026-11-24T05:59:28.662Z
updated: 2026-11-25T09:26:16.959Z
appearance:
  mark_radius: large
  preview: 01M8632SFSXVBWDM1ZA4F8JYY5
---

<!-- block 01M8626J4QGTZQJR1J4DRHM68V -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ]]

<!-- block 01M8632SEYMHB4Z9RWPTGSJ4Q7 -->

## What it decides

`apps/openloop-app` is a Tauri v2 shell in Rust with a Svelte 5 + TypeScript window built by Vite and pnpm, "so it can follow OpenLoop to other hosts", and it is never on a real-time path ([AI.md § Architecture](code:AI.md#L21-L26), [main.rs](code:apps/openloop-app/src-tauri/src/main.rs)). It talks to `openloopd` only through the control API and changes only what `openloopd` lets it change ([README § Desktop app](code:README.md#L420-L503)).

A sidebar of pages — Overview, Headsets, Library, Connection, Audio, Log, Telemetry, with Settings at the foot — ⌘1 to ⌘7 and ⌘, choose a page, ⌃⌘S folds the sidebar to icons, and the window reopens on the page it was left on ([nav.ts](code:apps/openloop-app/src/lib/nav.ts), [App.svelte](code:apps/openloop-app/src/App.svelte)). A saved setting that needs a restart keeps a banner over every page until `openloopd` restarts ([RestartBanner.svelte](code:apps/openloop-app/src/lib/RestartBanner.svelte)).

## Status

It has run only against the mock `openloopd` so far ([README](code:README.md#L115-L117)).

<!-- block 01M8632SH5YZD1FFZJ532PSR4X -->

## What it looks like

![The Overview page against the mock openloopd with no headset linked: openloopd's state, the headset area (an icon when the 3D model is absent) and cards for Headsets, Library and Audio](media/01M8632SG6YJF5N5HH8XB91HY6.png)

<!-- block 01M8626J4RVRMF7EBF388NM044 -->

## The folder

[apps/openloop-app/src-tauri](code:apps/openloop-app/src-tauri)

<!-- block 01M8626J4S22SCHP2G2M9PFBDQ -->

## Start here

- [src/main.rs](code:apps/openloop-app/src-tauri/src/main.rs)
- [Cargo.toml](code:apps/openloop-app/src-tauri/Cargo.toml)

<!-- block 01M8636AV7VRCRQB2QGH8R5VZC -->

## Related

- [Control API: one JSON object per line on a user-only Unix socket](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21)
- [The mock openloopd reuses openloopd's own telemetry code by path](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SJJDM1GBE787R99199T)

<!-- block 01M890DFK1G80MEN9C68T7HMN2 -->

## What it talks to

- uses [openloop-control (control API)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21) for the request and response types of every window command ([Cargo.toml\:18](code:apps/openloop-app/src-tauri/Cargo.toml#L18), [control.rs\:8](code:apps/openloop-app/src-tauri/src/control.rs#L8))
- sends to [openloopd](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R) for every window command, and the tray's Status ([control.rs\:34](code:apps/openloop-app/src-tauri/src/control.rs#L34), [tray.rs\:63](code:apps/openloop-app/src-tauri/src/tray.rs#L63))
- used by [Desktop app window (Svelte)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH) for the Tauri commands in api.ts ([api.ts\:18-43](code:apps/openloop-app/src/lib/api.ts#L18-L43), [main.rs\:16](code:apps/openloop-app/src-tauri/src/main.rs#L16))
- used by [Telemetry page](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SN7C0XCPWEEPWKH4EH3) for telemetry, its catalogue, usage, dump and clear ([feed.svelte.ts\:111](code:apps/openloop-app/src/lib/feed.svelte.ts#L111), [feed.svelte.ts\:146-150](code:apps/openloop-app/src/lib/feed.svelte.ts#L146-L150))
- used by [Library page](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN) for drafting, launching and removing apps ([Library.svelte\:86](code:apps/openloop-app/src/lib/Library.svelte#L86), [Library.svelte\:242](code:apps/openloop-app/src/lib/Library.svelte#L242))
