---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S3R5YHWQPSVH3R6B7SJ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4VCHVFFTDCPPA2AZ57
address: 1g1
tags:
  - build
  - decision
  - quest
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
    label: constrains
    direction: to
title: "The APK is packaged with the SDK command-line tools, without Gradle"
created: 2026-11-24T06:14:53.304Z
updated: 2026-11-25T09:26:19.827Z
appearance:
  preview: 01M8632QNXQZH6PCSFFG4PME3B
---

<!-- block 01M8632S3S16G49B027TEVNWBG -->

## What it decides

[scripts/quest-apk.sh](code:scripts/quest-apk.sh) builds `openloop-quest` for `aarch64-linux-android`, stages it with the Khronos loader ([quest-loader.sh](code:scripts/quest-loader.sh), built into `build/quest-loader`), links the manifest with `aapt2`, zipaligns and signs with the debug keystore into `build/openloop-quest.apk`; `--install` installs it with adb ([README § Build and install the Quest app](code:README.md#L283-L296)).

Installing still needs developer mode and `adb`, whichever way the app then reaches the Mac; USB networking itself needs no developer mode ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L507-L508)).

The loader inside the APK is used under Apache-2.0 (see the licensing branch).

<!-- block 01M8636AV6VSQFNX4CQ58DBJ7K -->

## Related

- [OpenXR headers are used under MIT; the loader in the Quest APK under Apache-2.0](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TB8HBPF50B3TBNY5SV5)
