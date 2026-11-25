---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S9KJ4SXRW2X7SGY7QY9
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
address: 1g7a
tags:
  - decision
  - menu
  - quest
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632S8PWV542BD4P0M5B3V7
    label: constrains
    direction: to
title: "The laser is a quad layer composited over the menu, so it sits at true depth in both eyes"
created: 2026-11-24T06:14:53.491Z
updated: 2026-11-25T09:26:20.001Z
appearance:
  preview: 01M8632S92A7QJKS5K0R57S0DJ
---

<!-- block 01M8632S9K7ZS9VRP99F5FAVPN -->

## What it decides

The controller that last pulled its trigger points: a beam runs from its aim pose to where the ray meets the panel (1.5 m on a miss, stopped at the panel's surface so it never runs behind it), and a ring with a dot marks the spot, tightening while the trigger is held ([pointer.rs](code:apps/quest/src/pointer.rs), [docs/ARCHITECTURE.md § Quest client](code:docs/ARCHITECTURE.md#L599-L608)).

## Why a layer, and why the ring is in the panel's shader

The beam is a quad layer submitted after the menu's, "so the compositor draws it over the panel at its true depth in both eyes and reprojects it with the latest head pose"; the quad turns about its length to face the viewer, and its picture is painted once at start. The ring is drawn by the shader that already copies the menu canvas into its swapchain each frame, "so moving it never re-rasterises the canvas". Both show only while the menu is open and the pointing controller is tracked.
