---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RFDHGZQTS9CYTKW89A7
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RBH52FQE8SR3KKCFGZR
address: 1d9e
tags:
  - app-library
  - decision
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QZ8NFR65FATSY9D9ENM
    label: builds on
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RE5TZJHTKP9XZN0EGAE
    label: builds on
    direction: to
title: An app is in front when its pid or process group runs the session begun last
created: 2026-11-24T06:14:52.653Z
updated: 2026-11-25T09:26:20.927Z
appearance:
  preview: 01M8632RBS5CFNWGXDFSX2YRMF
---

<!-- block 01M8632RFDMHRAJTRMGRG4705Y -->

[docs/ARCHITECTURE.md#L233-L240](code:docs/ARCHITECTURE.md#L233-L240)

<!-- block 01M8632RFDZ8N5R8M75B1VJ2A3 -->

## What it decides

An app is in front when its pid, or its process group, is the pid or audit-token pid of the session in front. `LaunchApp` for a running app makes its newest running session the one in front, as `xrBeginSession` does (video, sound and haptics follow), and for a bundle also runs `open -a`, which brings its windows forward through LaunchServices; a command's windows are not brought forward. A running app with no OpenXR session cannot be put in front: the control API says so and the headset gets an `AppNotice` ([docs/ARCHITECTURE.md § In front](code:docs/ARCHITECTURE.md#L233-L240)).
