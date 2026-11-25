---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632SSPFDRH9Y7BVGKPQNC6
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TA82QAKGGM96A1CZJ52
address: 1l5
aliases:
  - 1h6
tags:
  - decision
  - desktop-app
  - licensing
links:
  - did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M890701JE8RGZN3P1EDZ08YH
    label: constrains
    direction: to
title: "Settings' credits are read from THIRD_PARTY_NOTICES.md when the window is built"
created: 2026-11-24T06:14:54.006Z
updated: 2026-11-25T09:26:20.246Z
appearance:
  preview: 01M8632ST4NDHFC5QR9QJ1E46F
---

<!-- block 01M8632SSQ3T3FSSJRJBF1VD3V -->

## What it decides

The Settings page shows the app's version, its licence and the credits for everything it ships, "read from THIRD_PARTY_NOTICES.md when the app is built" ([notices.ts](code:apps/openloop-app/src/lib/notices.ts#L1-L4), [vite.config.ts](code:apps/openloop-app/vite.config.ts#L14), [Settings.svelte](code:apps/openloop-app/src/lib/Settings.svelte)), plus the theme switch — light, dark or the Mac's appearance, kept in `localStorage` and applied before the first paint ([theme.svelte.ts](code:apps/openloop-app/src/lib/theme.svelte.ts), [ThemeSwitch.svelte](code:apps/openloop-app/src/lib/ThemeSwitch.svelte)).

## Why

One source: the app's credits are exactly the notices file's lists, so they cannot drift apart ([THIRD\_PARTY\_NOTICES.md](code:THIRD_PARTY_NOTICES.md#L13-L15)). A missing table is a build error, not an empty page ([notices.ts](code:apps/openloop-app/src/lib/notices.ts#L20)).

<!-- block 01M8636AV7QCEQ6WYNQ5WMQ6M2 -->

## Related

- [Licensing: MIT or Apache-2.0, and every third-party item listed in THIRD\_PARTY\_NOTICES.md](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TA82QAKGGM96A1CZJ52)
- [The 3D Quest 3 model is AVILOV's, CC BY 4.0, credited on the Settings page](sloppy:did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TC71CESYVJJCYPS29C8)
