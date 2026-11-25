---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RGNCGJKP172Z47HNGTH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9g
tags:
  - app-library
  - decision
  - desktop-app
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890702WTJZSN48GMY202PZN
    label: constrains
    direction: to
title: "Adding a running app reads it from the kernel and fills the form; nothing registers itself"
created: 2026-11-24T06:14:52.693Z
updated: 2026-11-25T09:26:19.067Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RGNTTY0ZAVKY2MNK3H4 -->

## What it decides

Each `AppSession` carries `app_id`, the registered app it is a run of. For a session without one, `DraftApp { session }` reads the process from the kernel — `proc_pidpath`, `KERN_PROCARGS2`, the working folder from `PROC_PIDVNODEPATHINFO` ([process.rs](code:apps/openloopd/src/process.rs)) — and answers a registration: a bundle's main program becomes `Launch::Bundle`, anything else `Launch::Command` with its arguments and working folder (never its environment), named after what the app told OpenXR ([docs/ARCHITECTURE.md § Adding a running app](code:docs/ARCHITECTURE.md#L286-L294)).

## Why nothing is registered

The desktop app lists the session under "Running, not in library" with "Add to library", which opens the form filled in "for the person to check and add" ([README](code:README.md#L483-L485), [Library.svelte](code:apps/openloop-app/src/lib/Library.svelte)). The environment is never copied.

<!-- block 01M8632RHWDEJ38WG6BPBA6WJS -->

## What it looks like

![Add to library on a running app opens the form filled in from the process: program, arguments, working folder, name and id](media/01M8632RH6EYN9F7A2NW2JAEAT.png)

<!-- block 01M8636AV56YMZ9DY7SFNBREEZ -->

## Related

- [The desktop app: Tauri and Svelte, so it can follow OpenLoop to other hosts](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH)
