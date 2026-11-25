---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RETMZMQWGRYHA4RE2Y7
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9d
tags:
  - app-library
  - invariant
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
    label: constrains
    direction: to
title: "Stop: SIGTERM to the group, SIGKILL 5 s later, reaped only under the registry's lock"
created: 2026-11-24T06:14:52.634Z
updated: 2026-11-25T09:26:18.990Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632REVRBE01A75Z5H41AMR -->

[apps/openloopd/src/launch.rs#wait\_exited](code:apps/openloopd/src/launch.rs#wait_exited)

<!-- block 01M8632REVX306WX9YB70SEQMW -->

## The invariant

SIGTERM to the app's process group, SIGKILL 5 s later if it is still there ([STOP\_GRACE](code:apps/openloopd/src/library.rs#STOP_GRACE)). A reaper thread waits with `waitid(WNOWAIT)` ([wait\_exited](code:apps/openloopd/src/launch.rs#wait_exited)), "so it is reaped only under the registry's lock and its pid can never be signalled after reuse" ([docs/ARCHITECTURE.md § Stop](code:docs/ARCHITECTURE.md#L228-L232)). `last_error` records a failed start, a nonzero exit, a death by signal or a kill after the grace; a clean exit leaves it empty.

`StopSession`, for apps started outside OpenLoop, signals the process alone — never its group, "since it may hold the shell that started it" — and SIGKILLs only if that pid still runs the same executable ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L167-L171)).
