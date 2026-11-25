---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QYSAWJ1J43DMPKTEHR4
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
address: 1d1
tags:
  - build
  - decision
  - openloopd
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
    label: constrains
    direction: to
title: "openloopd is a launchd agent with no Dock icon; ensure keeps the headset link across app relaunches"
created: 2026-11-24T06:14:52.121Z
updated: 2026-11-25T09:26:18.128Z
appearance:
  preview: 01M8632QYJFM9NV4YH0MNXE2XP
---

<!-- block 01M8632QYTS4YCG1RXDVY2QVT1 -->

## What it decides

On the Mac OpenLoop is background software and never takes a Dock slot: `openloopd` is a per-user launchd agent that starts at login and runs whether or not any UI is open ([docs/ARCHITECTURE.md § Processes](code:docs/ARCHITECTURE.md#L38-L45)). [scripts/openloopd.sh](code:scripts/openloopd.sh) builds it, signs a copy into `~/Library/Application Support/OpenLoop/`, installs `dev.openloop.openloopd.plist` (`MachServices`, `KeepAlive`, `ProcessType Interactive`, `ThrottleInterval 1`, `LimitLoadToSessionType Aqua`) and logs to `~/Library/Logs/OpenLoop/openloopd.log` ([docs/ARCHITECTURE.md § Today](code:docs/ARCHITECTURE.md#L776-L781)). Every command is safe to repeat ([README § Managing openloopd](code:README.md#L403-L418)).

## Why `ensure`

`scripts/run.sh` runs `ensure` before every app, which restarts `openloopd` only when its binary or plist changed, "so the headset's link survives relaunching an app" ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L779-L781)).

## Trap

The plist is rebuilt from the environment on every `install` and `ensure`, so a setting such as `OPENLOOP_AUDIO=off` given only to `install` is dropped the next time `run.sh` runs; keep such variables in your shell profile ([README § Hear the app](code:README.md#L358-L361)).
