---
ref: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8632QM5GMEB83Z48NKKDXEF
parent: did:syr:z6MkvZTKZvVdM3NkCn5LzHNCCVeg5FszRUeDqedeMad9WfQD/01M8626J4J76QVM9ED8AGBB8PJ
address: 1a
tags:
  - overview
  - rules
title: "Project rules every change is held to (AI.md)"
created: 2026-11-24T06:14:51.781Z
updated: 2026-11-24T06:16:49.793Z
appearance:
  mark_radius: large
  preview: 01M8632QMCG4HAG9CGZ4BG534E
---

<!-- block 01M8632QM6R7Y0AKSXZHT997VE -->

## What it holds

[AI.md](code:AI.md) is the single source of truth for every agent and human contributor; `CLAUDE.md`, `AGENTS.md`, `GEMINI.md` and `CONVENTIONS.md` are symbolic links to it ([README § Contributing](code:README.md#L667-L678)). It keeps only what every task needs — the stack, the toolchain, the real-time rule, the comment rule and the commit rule — and sends architecture detail to [docs/ARCHITECTURE.md](code:docs/ARCHITECTURE.md) ("Keep that detail there, not in this file", [AI.md § Architecture](code:AI.md#L15-L19)).

The notes under this one take those rules one at a time, with what each protects.
