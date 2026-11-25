---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TC71CESYVJJCYPS29C8
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632TA82QAKGGM96A1CZJ52
address: 1l2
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
title: "The 3D Quest 3 model is AVILOV's, CC BY 4.0, credited on the Settings page"
created: 2026-11-24T06:14:54.599Z
updated: 2026-11-25T09:26:20.608Z
appearance:
  preview: 01M8632ST4NDHFC5QR9QJ1E46F
---

<!-- block 01M8632TC776VCATE3452F575W -->

[THIRD\_PARTY\_NOTICES.md#L316-L328](code:THIRD_PARTY_NOTICES.md#L316-L328)

<!-- block 01M8632TC8TX5C7BGAYT33QTKM -->

## What it decides

`quest3.glb` is made from "Oculus Quest 3" by AVILOV (sketchfab.com/avilov) under CC BY 4.0, modified (simplified to about 40,000 triangles, textures resized and recompressed as WebP, geometry compressed with meshopt). The app shows it on the Overview and, apart, on the Telemetry page's pose view ([THIRD\_PARTY\_NOTICES § The desktop app's 3D headset](code:THIRD_PARTY_NOTICES.md#L316-L328), [HeadsetModel.svelte](code:apps/openloop-app/src/lib/HeadsetModel.svelte), [PoseScene.svelte](code:apps/openloop-app/src/lib/PoseScene.svelte)).

## Why the credit appears twice

CC BY asks for the credit with the work: it is in the notices file and the app shows the same credit on its Settings page, read from that file at build time ([README](code:README.md#L438-L440)). "Meta Quest" is Meta's trademark; the model is a likeness of the headset, not Meta's artwork.

<!-- block 01M8634NTCM4YTHEY5BXA4MJ5Y -->

## What it looks like

![The model in use: the Telemetry page's pose charts over the headset and controllers cut from AVILOV's model](media/01M8632TD5ZTNYF2V45NH7QQGJ.png)
