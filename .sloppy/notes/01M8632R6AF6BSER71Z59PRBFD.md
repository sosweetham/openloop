---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R6AF6BSER71Z59PRBFD
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
address: 1d7b
tags:
  - audio
  - invariant
  - known-issue
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R9NY5E72HKACPCVCXR4
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4ZZD6CVY7H24A6X5MY
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8903R9NY5E72HKACPCVCXR4
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
    label: constrains
    direction: to
title: Never touch Core Audio while a permission prompt may be pending
created: 2026-11-24T06:14:52.362Z
updated: 2026-11-25T09:26:18.587Z
appearance:
  preview: 01M8632R5G4PXDZV3HXDDD1ERP
---

<!-- block 01M8632R6A39MC3HVS7GT5R9VM -->

## The invariant

Until an `audio-permission` or `audio-check` run receives audio and writes `audio-granted` beside the binary, the agent never touches Core Audio. A HAL call that stalls, or IO that delivers nothing, writes `audio-blocked`, and nothing touches Core Audio again until a person answers the prompt and runs `audio-permission --prompt-answered` ([latch.rs](code:packages/rust/audiotap/src/latch.rs), [audio.rs](code:apps/openloopd/src/audio.rs#L1-L8), [docs/ARCHITECTURE.md § Permission](code:docs/ARCHITECTURE.md#L458-L470)). The marker file carries the block across restarts "so a relaunched service cannot retry either".

## Why

"A tap operation issued while a prompt was pending once wedged coreaudiod, and with it audio for every app on the Mac, for hours" ([latch.rs](code:packages/rust/audiotap/src/latch.rs#L1-L5)). The recovery is in [README § Troubleshooting](code:README.md#L584-L587): answer the prompt, restart `coreaudiod` and `audiomxd`. The script refuses to run while a system alert is on screen ([scripts/openloopd.sh](code:scripts/openloopd.sh#L218-L230)).

<!-- block 01M8636AV4EJPGNEM7WWVB5ZBS -->

## Related

- [The capture permission belongs to the installed binary, granted once as a launchd job](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R6VZ4ZVY4A50KGF4P84)
