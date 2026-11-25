---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SACPM9SNX49133FAVPK
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
address: 1g7b
tags:
  - app-library
  - invariant
  - menu
  - quest
  - real-time
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
    label: constrains
    direction: to
title: "The render thread never sends: library requests go through a one-slot mailbox"
created: 2026-11-24T06:14:53.516Z
updated: 2026-11-25T09:26:20.019Z
appearance:
  preview: 01M8632S92A7QJKS5K0R57S0DJ
---

<!-- block 01M8632SADCP7ZD2QBTZZKK7A1 -->

## The invariant

The network thread folds `Library`, `AppIcon` and `AppNotice` into a `Shelf` and hands the render thread immutable `Library` snapshots on every change; the menu's launch and stop requests go back through a one-slot lock-free `Requests` mailbox the network thread drains after its next read ([library.rs](code:apps/quest/src/library.rs#L1-L4), [docs/ARCHITECTURE.md § The headset](code:docs/ARCHITECTURE.md#L268-L279)).

## How tiles behave

Eight tiles a page ([PER\_PAGE](code:apps/quest/src/menu.rs#PER_PAGE)) with ‹ › paging: icon (or a coloured tile with the initial until it arrives), name and a Running / In front / Starting… / Stopping… badge. A launch settles when the app is in front, a stop when it no longer runs, or on a matching `AppNotice`, or after 20 s without news ([PENDING\_FOR](code:apps/quest/src/menu.rs#PENDING_FOR)). The copy is emptied when the link drops.

<!-- block 01M8636AV8KYE34X4YSG45KH26 -->

## Related

- [Known issue: the render thread sends under the link's writer lock](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S6XY5S7SZFCAT62H1W6)
