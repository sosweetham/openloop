---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TB8HBPF50B3TBNY5SV5
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TA82QAKGGM96A1CZJ52
address: 1l1
tags:
  - decision
  - licensing
  - quest
  - runtime
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J57P1T6JRXYGBJ9EKTN
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J57P1T6JRXYGBJ9EKTN
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J5CHG9GZJP23Q03YMXT
    label: constrains
    direction: to
title: "OpenXR headers are used under MIT; the loader in the Quest APK under Apache-2.0"
created: 2026-11-24T06:14:54.568Z
updated: 2026-11-25T09:26:20.567Z
appearance:
  preview: 01M8632ST4NDHFC5QR9QJ1E46F
---

<!-- block 01M8632TB9900671AB8DFJ9XNY -->

[THIRD\_PARTY\_NOTICES.md#L330-L349](code:THIRD_PARTY_NOTICES.md#L330-L349)

<!-- block 01M8632TB9A36QZ6XFG6RYGMP5 -->

## What it decides

The generated bindings ([bindings.rs](code:packages/rust/openxr-abi/src/bindings.rs)) and dispatch table ([generated.rs](code:packages/rust/runtime/src/generated.rs)) come from headers and a registry offered as `Apache-2.0 OR MIT`; OpenLoop uses them under MIT ([THIRD\_PARTY\_NOTICES § 1](code:THIRD_PARTY_NOTICES.md#L19-L29)).

`libopenxr_loader.so` in the Quest app is used under Apache-2.0, "because some generated loader files are under Apache-2.0 only"; it carries jsoncpp (used under MIT), jnipp (MIT) and android-jni-wrappers (BSL-1.0). The NDK's libc++ is linked statically under Apache-2.0 WITH LLVM-exception, which waives notices for object code ([THIRD\_PARTY\_NOTICES § 3](code:THIRD_PARTY_NOTICES.md#L330-L349)).
