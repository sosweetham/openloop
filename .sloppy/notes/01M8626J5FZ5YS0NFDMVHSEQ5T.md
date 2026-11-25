---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5FZ5YS0NFDMVHSEQ5T
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB
address: 1k3
tags:
  - build
  - licensing
  - runtime
title: "Khronos OpenXR-SDK-Source is a pinned git submodule, release-1.1.65"
created: 2026-11-24T05:59:28.687Z
updated: 2026-11-25T09:26:01.568Z
appearance:
  preview: 01M8632QNXQZH6PCSFFG4PME3B
---

<!-- block 01M8626J5FYEPMD0YAYDQM3J4K -->

north: [[did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB]]

<!-- block 01M8632T8D74F6YN115NMTAH8F -->

## What it decides

`third_party/OpenXR-SDK-Source` points to KhronosGroup/OpenXR-SDK-Source at release-1.1.65 ([.gitmodules](code:.gitmodules)): the loader, headers, registry and `hello_xr`. Its files are not part of this repository; once fetched they are under that project's licences ([THIRD\_PARTY\_NOTICES § 1](code:THIRD_PARTY_NOTICES.md#L31-L36)). [scripts/openxr-sdk.sh](code:scripts/openxr-sdk.sh) builds it into `build/`.

`git submodule update --init` fetches it if the clone lacked `--recurse-submodules` ([README § Build](code:README.md#L242-L250)).

<!-- block 01M8626J5GT7F5FBG21XGQZTMZ -->

## The folder

[third\_party](code:third_party)

<!-- block 01M890DFK0PG0EGGDKCJHMF92M -->

## What it talks to

- read by [openloop-openxr-gen](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J58J4WCG34M8DQ2ZTKM) for the xr.xml registry ([openxr-abi.sh:29](code:scripts/openxr-abi.sh#L29), [main.rs:51](code:packages/rust/openxr-gen/src/main.rs#L51))
- used by [openloop-openxr-abi](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J57P1T6JRXYGBJ9EKTN) for the OpenXR headers bindgen reads ([wrapper.h:5-6](code:packages/rust/openxr-abi/wrapper.h#L5-L6), [openxr-abi.sh:8](code:scripts/openxr-abi.sh#L8))
- used by [Scripts](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5E951XAG7MNT9RW9YB) for the SDK build and xr.xml ([openxr-abi.sh:13](code:scripts/openxr-abi.sh#L13), [openxr-abi.sh:29](code:scripts/openxr-abi.sh#L29))
