---
title: "Backlog Deferred"
description: "Work packages nobody starts until Daniel says so, by reason: GPU work, a person at a device, not needed by the organization."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

Deferred by Daniel on 2026-12-26. Nobody starts these until he says so.

## A GPU or graph rendering

Someone else does the GPU work later (Daniel, 2026-12-26). This covers the graph engine (`graph-render`), its shaders and its benchmarks.

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 06 | **Coarse tier**: 1M nodes ([[Case Selector]]) — 2026-10-23: bounded hierarchy queries, source-size selector and one-region aggregate navigation implemented; hermetic production-panel fixture and native million-node projection; Sophia copy: 3.68 s cold / 1.81 s warm for 199,257 nodes → 2; cached cuts/layouts and upstream full traversal remain open | `graph-render` ★ | — (04 merged) | L | a 1M-node fixture stays interactive |
| 62 | **3D on monitors and in headsets** ([[3D Graphs on Monitors and in Headsets]]): meaningful depth, billboard labels and click-to-fly; a camera with several views (side-by-side and anaglyph first); text in 3D and ray picking; then OpenXR (SteamVR, Monado) and WebXR | `graph-render` ★, `editors/graph` | — (a headset from step 4) | L (split per step) | the XR budget: 90 Hz with both eyes at 10 k nodes |

## A person at a device

A desktop, a phone, a Windows machine or a quiet machine.

Also: the [[Desktop FPS check]] (WP-02's last gate, and so WP-03's cutover), the [[Windows check]], and trying the Review and Runs extensions on a desktop.

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 01 | **60 FPS benchmark and baseline** (CED-R22): `editor-fps.mjs` measures frame intervals while typing, holding arrows, scrolling and dragging a selection, in an ordinary file and the 3 MB one | `packages/web/tests/e2e`, docs | — | S | p50/p95/max per interaction recorded in the roadmap |
| 02 | **60 FPS fixes**, profile-led | `code-view`, `editors/code-native` | 01 | M | p95 ≤ 16.7 ms, no frame > 50 ms, on web and desktop release builds |
| 03 | **Rust editor to default** (M3–M5 of the [[Rust Code Editor Roadmap]]): LSP parity, Moonkale context, cutover | `code-view`, `editors/code*`, `services/lsp*` | 02 | L (split per milestone) | each milestone's gate in the roadmap |
| 24 | **Android**: specs [[028]] (vault export/import, SAF folders) and [[029]] (name and icon from configuration) | `mobile` | — | M | on the S10e (release APK) |
| 55 | **The benchmark runner** ([[Benchmarks]]): the bench lock, the results database, the existing benchmarks moved in, then the frame gates and the no-growth test | `packages/web/tests/e2e`, a small runner | — | M | BM-04, 09, 11 and 25 recorded in the results database on a quiet machine |

## Not needed by a project of the organization

More work on the HelixDB, Turso, RocksDB and LadybugDB backends belongs here too. Security and dependency fixes in them are not deferred.

WP-31 to 35 are the frontend for oxilite and tiramemsu ([[Knowledge Graph Studio]]), in a repository of its own.

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 12 | **Supabase table editor study**: requirements only, no code ([[Scrutiny]] rules). Taken and adapted items go into [[Table Editor]], rejected ones into [[Scrutiny]] | docs only | — | S | both pages updated; Daniel reviews the rejections |
| 16 | **Schema view**: tables as nodes with one port per column, foreign keys as wires, using the canvas layer | `editors/table` or a new extension | 05, 12 | M | schema suite on the fixture's SQLite and DuckDB |
| 17 | **Postgres/Supabase source** (stub today) | `sources/sql` | — | M | read-only Postgres in CI (service container) |
| 18 | **Unison codebase as a graph source**: definitions, types and the dependency DAG, content-addressed (`NodeId::from_content`). Built alongside Sophia (WP-68), not replaced by it (Daniel, 2026-10-17; Sophia SR-23). **Implemented 2026-10-17:** default-off `unison`, read-only bounded UCM HTTP snapshots, schema fixture and native renderer-payload test; no new shared kinds; watch/edit/dialect later | new `sources/unison` | — | M | a Unison codebase opens as a source and draws in the graph view |
| 31 | **An oxilite store as a source**: SPARQL in the table, CONSTRUCT/DESCRIBE in the graph view, read-only (KG-01, 08, 09) | new extension repo; `ext-api` source contract | — | M | a demo store queried and drawn in the browser suite |
| 32 | **A language-server contribution point**, then `oxilite studio-server` for SPARQL, Turtle, Datalog and Cypher; run, explain, pins (KG-03, 05, 06) | `services/lsp-local` (discovery), ext-api ★ | 31 | M | completion from the store's vocabulary in a pinned `.rq` |
| 33 | **Trust**: resource view, inferred badges, "why?" proof trees as annotations, live SHACL diagnostics (KG-12, 15–17) | the extension; annotations (WP-19) helps | 31 | M | the demo's deliberate SHACL violation shows at its line, with its proof |
| 34 | **Schema registry** view and edits through oxilite's registry API (KG-19–22) | the extension, graph view styles | 31 | M | the zoo/garden/common scenario from the spec |
| 35 | **Layered memory**: tiramemsu as a source, statement junctions, the two-clock control, conflicts, a fact's life, saved answers (KG-27–36) | the extension, `graph-render` ★ (junction styling) | 31 | L (split) | tiramemsu's README questions answered in the UI |
| 41 | **Workflow runner** ([[Workflow Automation (n8n, Windmill)]]): run records and re-run from a step first | the run-record service (38), `editors/flow` | 38 | L | a three-step flow runs on file change, and each step's output is inspectable |
| 42 | **Databento market data** ([[Trading with Databento]]): the source with cost estimates and a local cache, typed schemas, symbology; then order-book views and replay | its own repository; WP-15 (typed cells), WP-40 (plots), WP-38 (runs) | 15, 40 | L (split) | a cached day of CME futures in the grid and as candlesticks, replayed |
| 44 | **JSON Canvas** read and write on the graph engine with canvas components | the canvas layer (WP-05), a new view | 05 | M | an Obsidian `.canvas` file opens, edits and saves back unchanged where untouched |
| 58 | **egui comparison spike**, only if revisited ([[egui and Dioxus]]): one egui app with the table grid and the graph engine, measured against the Dioxus panels | a throwaway crate | — | S | the benchmark numbers side by side, and a verdict |
| 73 | **herdr adapter** (AU-30 to AU-32), optional and off by default: herdr panes in the terminal panel, working/blocked/idle states on tabs and in the overview, "Run agent here" | a new extension, the terminal panel | 71 | M | with herdr installed, a pane attaches, shows its state and survives closing Moonkale; without herdr the extension only says so |
