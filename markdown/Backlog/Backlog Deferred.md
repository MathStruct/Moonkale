---
title: "Backlog Deferred"
description: "Work packages nobody starts until Daniel says so, by reason: GPU work, a person at a device, tags that only Daniel can create, not needed by the organization."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

Deferred by Daniel on 2026-12-26. Nobody starts these until he says so.

## A GPU or graph rendering

Someone else does the GPU work later (Daniel, 2026-12-26). This covers the graph engine (`graph-render`), its shaders and its benchmarks.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-06 | **Coarse tier, the rest** ([[Case Selector]]): cached cuts and layouts, the full traversal upstream in Sophia, nested navigation, persistent workspace overrides | partial | — | L | low | [[Case Selector]] | `graph-render` ★ | a 1M-node fixture stays interactive |
| WP-62 | **3D on monitors and in headsets:** meaningful depth, billboard labels and click-to-fly; a camera with several views (side-by-side and anaglyph first); text in 3D and ray picking; then OpenXR (SteamVR, Monado) and WebXR. A headset is needed from step 4 | planned | — | L (split per step) | low | [[3D Graphs on Monitors and in Headsets]] (Daniel, 2026-10-14) | `graph-render` ★, `editors/graph` | the XR budget: 90 Hz with both eyes at 10 k nodes |

## A person at a device

A desktop, a phone, a Windows machine or a quiet machine.

Also: the [[Desktop FPS check]] (WP-02's last gate, and so WP-03's cutover), the [[Windows check]], and trying the Review and Runs extensions on a desktop.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-01 | **60 FPS benchmark and baseline:** `editor-fps.mjs` measures frame intervals while typing, holding arrows, scrolling and dragging a selection, in an ordinary file and the 3 MB one | planned | — | S | medium | CED-R22 ([[Rust Code Editor Roadmap]]) | `packages/web/tests/e2e`, docs | p50/p95/max per interaction recorded in the roadmap |
| WP-02 | **60 FPS fixes,** profile-led | planned | WP-01 | M | medium | CED-R22 ([[Rust Code Editor Roadmap]]) | `code-view`, `editors/code-native` | p95 ≤ 16.7 ms, no frame > 50 ms, on web and desktop release builds |
| WP-03 | **Rust editor to default** (M3–M5 of the roadmap): LSP parity, Moonkale context, cutover | planned | WP-02 | L (split per milestone) | medium | [[Rust Code Editor Roadmap]] | `code-view`, `editors/code*`, `services/lsp*` | each milestone's gate in the roadmap |
| WP-24 | **Android:** vault export and import, SAF folders; name and icon from configuration | planned | — | M | medium | specs [[028]] and [[029]] | `mobile` | on the S10e (release APK) |
| WP-55 | **The benchmark runner:** the bench lock, the results database, the existing benchmarks moved in, then the frame gates and the no-growth test | planned | — | M | low | [[Benchmarks]] (Daniel, 2026-10-14) | `packages/web/tests/e2e`, a small runner | BM-04, 09, 11 and 25 recorded in the results database on a quiet machine |

## Waiting for tags in `moonkale-julia`

Deferred on 2026-12-26 until Daniel has time to create the tags: cloud sessions cannot create any, by `git push` or by GitHub's API. Daniel approved both tags. The order, each step waiting for the one before:

1. the tag `v0.9.0` of `moonkale-julia` on `23f21ec` (its `main`);
2. [PR 109](https://github.com/MathStruct/Moonkale/pull/109), with Moonkale's pin moved to `v0.9.0`;
3. the tag `ext-api-…` of Moonkale on that merge;
4. moonkale-julia PR 5, moved to that tag, then a tag of its own;
5. Moonkale pins it, registers the Lenticulum extension and lists it in [[Extension Catalogue]]; then WP-09c and WP-09d.

The part of WP-38 in `moonkale-julia` (RxInfer's callbacks, values inside subsystems) waits too.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-09a | **Edge directions in the flow model:** `Wire.direction`, set on a wire and drawn as an arrowhead, where the factor kind allows it | built, not merged: [PR 109](https://github.com/MathStruct/Moonkale/pull/109) | — | S | high | [[Julia and Lenticulum]], *WP-09*; LT-06 | `ext-api/flow.rs` ★, `editors/flow` | a direction is set, saved, reloaded and drawn; old files stay the same byte for byte |
| WP-09b | **Lenticulum library and its code generation,** linear-Gaussian factors first | built, not merged: [moonkale-julia PR 5](https://github.com/MathStruct/moonkale-julia/pull/5) | WP-09a with its `ext-api` tag | M | high | [[Julia and Lenticulum]], *WP-09* | moonkale-julia, `distribution` | a chain with data generates a program whose marginals match a dense solve |
| WP-09c | **Built, run and drawn:** a browser suite with real Julia, from the *Run* button | planned | WP-09b | S | high | [[Julia and Lenticulum]], *WP-09* | `packages/web/tests/e2e` | the values stand on variables and factors; skipped where Julia is missing |
| WP-09d | **A graph built in Julia opens in the flow editor,** written as a `.flow.json` | planned | WP-09b | M | medium | [[Julia and Lenticulum]], *WP-09*; LT-04 | moonkale-julia (`Moonkale.jl`) | a graph with a plate opens with all its nodes and edges |

## Not needed by a project of the organization

More work on the HelixDB, Turso, RocksDB and LadybugDB backends belongs here too. Security and dependency fixes in them are not deferred.

WP-31 to 35 are the frontend for oxilite and tiramemsu ([[Knowledge Graph Studio]]), in a repository of its own.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-12 | **Supabase table editor study:** requirements only, no code ([[Scrutiny]] rules). Taken and adapted items go into [[Table Editor]], rejected ones into [[Scrutiny]] | planned | — | S | low | [[Table Editor]] | docs only | both pages updated; Daniel reviews the rejections |
| WP-16 | **Schema view:** tables as nodes with one port per column, foreign keys as wires, using the canvas layer | planned | WP-12 | M | low | [[Data Sources]]; [[Use Cases]] | `editors/table` or a new extension | schema suite on the fixture's SQLite and DuckDB |
| WP-17 | **Postgres/Supabase source** (no code yet) | planned | — | M | low | [[Data Sources]] | `sources/sql` | read-only Postgres in CI (service container) |
| WP-18 | **Unison source, the rest:** watching, editing, a query dialect. The read-only snapshot source is built, default-off | partial | — | M | low | Daniel, 2026-10-17 (built alongside Sophia; SR-23) | `sources/unison` | a codebase updates without reopening; edits and queries as specified |
| WP-31 | **An oxilite store as a source:** SPARQL in the table, CONSTRUCT/DESCRIBE in the graph view, read-only | proposed | — | M | low | KG-01, 08, 09 ([[Knowledge Graph Studio]] (proposal, 2026-10-14)) | new extension repo; `ext-api` source contract | a demo store queried and drawn in the browser suite |
| WP-32 | **A language-server contribution point,** then `oxilite studio-server` for SPARQL, Turtle, Datalog and Cypher; run, explain, pins | proposed | WP-31 | M | low | KG-03, 05, 06 ([[Knowledge Graph Studio]] (proposal, 2026-10-14)) | `services/lsp-local` (discovery), ext-api ★ | completion from the store's vocabulary in a pinned `.rq` |
| WP-33 | **Trust:** resource view, inferred badges, "why?" proof trees as annotations, live SHACL diagnostics. Goes better after WP-19 | proposed | WP-31 | M | low | KG-12, 15–17 ([[Knowledge Graph Studio]] (proposal, 2026-10-14)) | the extension | the demo's deliberate SHACL violation shows at its line, with its proof |
| WP-34 | **Schema registry** view and edits through oxilite's registry API | proposed | WP-31 | M | low | KG-19 to 22 ([[Knowledge Graph Studio]] (proposal, 2026-10-14)) | the extension, graph view styles | the zoo/garden/common scenario from the spec |
| WP-35 | **Layered memory:** tiramemsu as a source, statement junctions, the two-clock control, conflicts, a fact's life, saved answers | proposed | WP-31 | L (split) | low | KG-27 to 36 ([[Knowledge Graph Studio]] (proposal, 2026-10-14)) | the extension, `graph-render` ★ (junction styling) | tiramemsu's README questions answered in the UI |
| WP-41 | **Workflow runner:** run records and re-run from a step first | proposed | WP-38 | L | low | [[Workflow Automation (n8n, Windmill)]] (Daniel, 2026-10-14) | the run-record service, `editors/flow` | a three-step flow runs on file change, and each step's output is inspectable |
| WP-42 | **Databento market data:** the source with cost estimates and a local cache, typed schemas, symbology; then order-book views and replay | proposed | WP-38, WP-40 | L (split) | low | [[Trading with Databento]] (a friend of Daniel's, 2026-10-14) | its own repository | a cached day of CME futures in the grid and as candlesticks, replayed |
| WP-44 | **JSON Canvas** read and write on the graph engine with canvas components | proposed | — | M | low | [[Editor Prior Art (Obsidian, VS Code, Zed)]] (2026-10-14) | the canvas layer, a new view | an Obsidian `.canvas` file opens, edits and saves back unchanged where untouched |
| WP-58 | **egui comparison spike,** only if revisited: one egui app with the table grid and the graph engine, measured against the Dioxus panels | proposed | — | S | low | [[egui and Dioxus]] (Daniel, 2026-10-14) | a throwaway crate | the benchmark numbers side by side, and a verdict |
| WP-73 | **herdr adapter,** optional and off by default: herdr panes in the terminal panel, working/blocked/idle states on tabs and in the overview, "Run agent here" | planned | — | M | low | AU-30 to AU-32 ([[Agents in the UI and on the Graph]]; Daniel, 2026-10-29) | a new extension, the terminal panel | with herdr installed, a pane attaches, shows its state and survives closing Moonkale; without herdr the extension only says so |
