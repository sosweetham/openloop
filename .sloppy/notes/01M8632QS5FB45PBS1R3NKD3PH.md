---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QS5FB45PBS1R3NKD3PH
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b6
tags:
  - decision
  - runtime
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: "Interaction profiles: Touch, Touch Plus and simple controller, first suggested one wins"
created: 2026-11-24T06:14:51.941Z
updated: 2026-11-25T09:26:17.711Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QS5F2WYH104SH7RN8SP -->

## What it decides

Suggested bindings are stored per interaction profile; the session picks the first profile it can emulate that the app suggested bindings for, and reads its inputs from the controller state the headset streams ([actions.rs](code:packages/rust/runtime/src/actions.rs#L1-L3)). Emulated: `meta/touch_plus_controller`, `oculus/touch_controller`, `khr/simple_controller` ([actions.rs](code:packages/rust/runtime/src/actions.rs#L30-L32)) — buttons, triggers, grips, thumbsticks, touch sensors and haptics ([README § What works today](code:README.md#L94-L97)).

Spaces all resolve against the headset's STAGE (floor at y = 0), and a recenter moves the LOCAL anchor ([space.rs](code:packages/rust/runtime/src/space.rs), [session.rs](code:packages/rust/runtime/src/session.rs)). The Meta-button recenter gate requires Godot to receive `pose_recentered` ([docs/ROADMAP.md § Quality gates](code:docs/ROADMAP.md#L41)).
