---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RKGZZY17XK4Q3XNQDN6
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
address: 1d10a
tags:
  - format
  - invariant
  - telemetry
edges:
  - to: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632RJVEQ01J7P42CZ0GPAS
    label: constrains
    direction: to
title: "Series ids are a contract and are never reused; no value is NaN, null or empty"
created: 2026-11-24T06:14:52.784Z
updated: 2026-11-25T09:26:19.127Z
appearance:
  preview: 01M8632RK5A1TEVYPFCE1ST6S1
---

<!-- block 01M8632RKG3MKA7QJ000PWTMR4 -->

## The invariant

`TelemetryCatalog` lists every series with its id, name, unit, group (`link`, `video`, `audio`, `tracking`, `headset`) and track; "ids are the contract with the desktop app and with chunks written by other builds, so an id is never reused for another meaning" ([catalog.rs](code:apps/openloopd/src/telemetry/catalog.rs#L1-L3)).

A value the source did not have (no link, an inactive controller) is no value: NaN in memory and on disk, `null` over the API and in JSON, empty in CSV ([docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md#L348-L351)). The charts leave a gap there.
