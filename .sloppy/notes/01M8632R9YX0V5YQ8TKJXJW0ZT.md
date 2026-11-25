---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632R9YX0V5YQ8TKJXJW0ZT
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
address: 1d8b
tags:
  - control-api
  - invariant
  - openloopd
  - real-time
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4SJYR2C6EW7822SV3R
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J50V8FH5WZNJ9A1FX21
    label: constrains
    direction: to
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4PB10MVNTAMERJA7EH
    label: constrains
    direction: to
title: "Status only copies what the link already publishes, holding each lock just long enough"
created: 2026-11-24T06:14:52.478Z
updated: 2026-11-25T09:26:18.911Z
appearance:
  preview: 01M8632R93NM1XB65H8WBN33K9
---

<!-- block 01M8632R9Y65T9PTW37KZAAYY9 -->

[apps/openloopd/src/control.rs#CONNECTIONS](code:apps/openloopd/src/control.rs#CONNECTIONS)

<!-- block 01M8632R9YN6T97ADDT3GQT4Y7 -->

## The invariant

An accept thread and a thread per connection, at most eight ([CONNECTIONS](code:apps/openloopd/src/control.rs#CONNECTIONS)), none real-time. A `Status` copies what the rest already publishes: the headset state with its lock held only to copy a few fields, as the NSXPC service does; the session list with its lock held only to clone handles, "never with the headset state's, which the link thread takes first"; the adb keeper's last device list; the USB network's interface ([docs/ARCHITECTURE.md § Threads](code:docs/ARCHITECTURE.md#L133-L138), [control.rs header](code:apps/openloopd/src/control.rs#L1-L4)).

## Why

The lock order keeps the link thread from ever waiting behind the desktop app. Calls time out after 5 s by default ([CALL\_TIMEOUT](code:packages/rust/control/src/lib.rs#CALL_TIMEOUT)), which is why the desktop app runs each command off its main thread ([src-tauri control.rs](code:apps/openloop-app/src-tauri/src/control.rs)).

<!-- block 01M8636AV4PZHTNQEMBGW93QMD -->

## Related

- [A real-time thread never allocates, locks or blocks](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QMKE9AR1FJQ478RFY9N)
