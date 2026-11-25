---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RCYY6BX3MK74TZ0VGX7
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9a
tags:
  - app-library
  - format
  - invariant
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: specified by
    direction: to
title: "apps.json is written whole before a change takes effect; bad entries are skipped, not fatal"
created: 2026-11-24T06:14:52.574Z
updated: 2026-11-25T09:26:17.104Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RCZSKKWB4F48MQMZM3K -->

[packages/rust/control/src/lib.rs#RegisteredApp](code:packages/rust/control/src/lib.rs#RegisteredApp)

<!-- block 01M8632RCZXQ9G0ZD5JWPGX8P4 -->

## The format

`apps.json` beside the settings (`OPENLOOP_APPS` moves it): `{"apps": [...]}` of [RegisteredApp](code:packages/rust/control/src/lib.rs#RegisteredApp) in registration order, written whole through a temporary file before a change takes effect ([save\_apps\_to](code:packages/rust/control/src/lib.rs#save_apps_to)). A missing file is an empty library; a broken one is logged and treated as empty (and replaced at the next registration); an entry that fails the checks or repeats an id is logged and skipped.

The checks ([validate](code:apps/openloopd/src/library.rs#validate)): [valid\_app\_id](code:packages/rust/control/src/lib.rs#valid_app_id) (1 to 64 of `a-z`, `0-9`, `-`), a name of 1 to 100 printable characters, absolute paths, environment names without `=`. The desktop app checks ids with a copy of `valid_app_id` ([docs/ARCHITECTURE.md § Registry](code:docs/ARCHITECTURE.md#L194-L202)).

## Why RemoveApp refuses a running app

"So a removal never kills anything as a side effect"; the answer says to stop it first.

<!-- block 01M890DFK20B7GF65CJNXSADA9 -->

## What it talks to

- read and written by [openloopd app library](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR) for the registered apps ([library.rs\:345](code:apps/openloopd/src/library.rs#L345), [library.rs\:422](code:apps/openloopd/src/library.rs#L422))
- specified by [openloop-control (control API)](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21) for its path and load and save ([lib.rs\:26](code:packages/rust/control/src/lib.rs#L26), [lib.rs\:255-258](code:packages/rust/control/src/lib.rs#L255-L258))
