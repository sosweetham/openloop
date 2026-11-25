---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9c
tags:
  - app-library
  - decision
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
    label: constrains
    direction: to
title: "Run the bundle's executable, not open -n -W, so openloopd has the app's own pid"
created: 2026-11-24T06:14:52.613Z
updated: 2026-11-25T09:26:18.971Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RE67DN807S7YT3ZGJ1V -->

## What it decides

A bundle starts as its executable, `Contents/MacOS/<CFBundleExecutable>` read with `plutil` ([bundle\_executable](code:apps/openloopd/src/launch.rs#bundle_executable)), with `/` as its working folder; a command runs in its `cwd` or the program's folder with its environment added to `openloopd`'s. stdin is `/dev/null`, output is appended to `~/Library/Logs/OpenLoop/apps/<id>.log` (a log over 8 MB starts afresh, [MAX\_LOG\_BYTES](code:apps/openloopd/src/launch.rs#MAX_LOG_BYTES)), and the app leads its own process group ([docs/ARCHITECTURE.md § Launch](code:docs/ARCHITECTURE.md#L207-L219)).

## Why not `open`

"Running the executable, not `open -n -W`, is what gives `openloopd` the app's own pid to report, signal and match to its OpenXR session, and passes it the environment; `open` would give only the pid of `open`."

## Consequences

The app is `openloopd`'s child, so macOS treats `openloopd` as responsible for it (a permission prompt the app causes names `openloopd`), and an `openloopd` restart leaves it running but forgotten. One run per app. Apps get OpenLoop's runtime manifest as `XR_RUNTIME_JSON` unless registered with `--no-openloop-runtime`.
