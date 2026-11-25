---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SHPDGKC1HRYJBY7PKGZ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
address: 1h1
tags:
  - decision
  - desktop-app
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
    label: constrains
    direction: to
title: The app lives in the menu bar and never takes a Dock slot
created: 2026-11-24T06:14:53.750Z
updated: 2026-11-25T09:26:20.077Z
appearance:
  preview: 01M8632SJ3HYQ0HEE8CNXW8Q5A
---

<!-- block 01M8632SHQAQB0JEJRVYQWGF15 -->

## What it decides

A tray icon under the accessory activation policy ([main.rs](code:apps/openloop-app/src-tauri/src/main.rs#L50-L53)) with `LSUIElement` set ([Info.plist](code:apps/openloop-app/src-tauri/Info.plist)). Its menu shows how the headset is linked (adb, USB networking, or not at all), opens the window, restarts `openloopd` and launches library apps; its status line is kept current from its own thread ([tray.rs](code:apps/openloop-app/src-tauri/src/tray.rs)). Closing the window leaves everything running; Quit is in the icon's menu.

## Why

"On the Mac, OpenLoop is background software and never takes a Dock slot" ([docs/ARCHITECTURE.md § Processes](code:docs/ARCHITECTURE.md#L38-L45)). Stream statistics are not in the tray yet.

<!-- block 01M8636AV734NFZMHZX3W97HBR -->

## Related

- [openloopd is a launchd agent with no Dock icon; ensure keeps the headset link across app relaunches](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QYSAWJ1J43DMPKTEHR4)
