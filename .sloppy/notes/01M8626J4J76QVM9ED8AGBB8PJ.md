---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1
tags:
  - overview
title: "OpenLoop: an OpenXR runtime for the Mac that streams to a Quest"
created: 2026-11-24T05:59:28.658Z
updated: 2026-11-24T06:16:15.946Z
appearance:
  mark_radius: large
  preview: 01M8629KH2WHWP2199GCA931RD
---

<!-- block 01M8632QJHFBGWB83PCMWRS56Q -->

## What OpenLoop is, and why it exists

OpenLoop is an OpenXR runtime plus the streaming system that lets it use a standalone headset as its display: today a Mac (Metal apps) streaming to a Meta Quest 3 over USB-C, meant to grow into a cross-platform OpenXR framework. It is not an engine or an SDK and has no game or app logic of its own: apps keep using the standard OpenXR API, and OpenLoop is what that API runs on ([README § What OpenLoop is](code:README.md#L14-L40), [AI.md § Project](code:AI.md#L7-L14)).

**Why\:** Apple ships no OpenXR runtime for macOS, and the headset makers' PC VR software runs on Windows (and some Linux) but not macOS, so a Mac developer otherwise rebuilds a headset package for every change or keeps a Windows PC for VR ([README § Why OpenLoop exists](code:README.md#L42-L57)).

Three parts, one process each\:

1. **The runtime**, `libopenloop_runtime.dylib`, loaded into the app's process by the Khronos loader ([packages/rust/runtime](code:packages/rust/runtime)).
2. **The service**, `openloopd`, a per-user launchd agent that owns the headset ([apps/openloopd](code:apps/openloopd)).
3. **The headset app**, `openloop.quest`, pure Rust on the Quest ([apps/quest](code:apps/quest)).

The desktop app ([apps/openloop-app](code:apps/openloop-app)) is the only visible surface on the Mac. The process model, frame path, clocks and transports are in [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md); milestones in [docs/ROADMAP.md](code:docs/ROADMAP.md).

<!-- block 01M8632QJK8D5DHX7WT6FDQD63 -->

## How to read this graph

Each branch below hangs one system; the notes under a branch each settle one decision, invariant, format or known issue, and point at the code they explain. Tags name the system (`runtime`, `ipc`, `openloopd`, `audio`, `control-api`, `app-library`, `telemetry`, `transport`, `stream`, `video`, `time`, `protocol`, `quest`, `playout`, `menu`, `desktop-app`, `testing`, `roadmap`, `build`, `licensing`, `security`, `real-time`, `rules`) and what kind of note it is (`overview` on a branch's first note, `decision`, `invariant`, `format`, `known-issue`, `open-question`, `test-gate`). Every note wears its system's icon (see the note on the pictures under licensing).

<!-- block 01M8632QJMWSZFGAP5G60PY1X6 -->

## Name

"OpenLoop" is a deliberate oxymoron: it closes the loop between the wearer and the experience, yet you can step out whenever you like, and the source is open. It began as Tether, after the USB cable, before Wi-Fi was planned ([README § Why "OpenLoop"](code:README.md#L59-L65)). An empty `apps/tetherd/src` folder from that name is still in the working tree, outside version control.

<!-- block 01M8626J4NF2X2W7WCZ54SS0Q6 -->

## Start here

- [README.md](code:README.md)
- [CONTRIBUTING.md](code:CONTRIBUTING.md)
- [Cargo.toml](code:Cargo.toml)
