---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QR5JQ92D8KVXFC42XCZ
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
address: 1b4
tags:
  - decision
  - runtime
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: "One extension, XR_KHR_metal_enable; Vulkan through MoltenVK is out of scope"
created: 2026-11-24T06:14:51.909Z
updated: 2026-11-25T09:26:17.587Z
appearance:
  preview: 01M8632QPBS8V91MPVXBTBNPKB
---

<!-- block 01M8632QR56MRWPPKJ4JQNQCVV -->

## What it decides

The runtime advertises exactly one instance extension, `XR_KHR_metal_enable` (ratified in OpenXR 1.1.40), listed in [extensions.txt](code:packages/rust/runtime/extensions.txt). Vulkan apps through MoltenVK are out of scope "until the Metal path is complete" ([docs/ARCHITECTURE.md § Graphics API](code:docs/ARCHITECTURE.md#L694-L697)); they are listed under Not yet in [README](code:README.md#L134-L135).
