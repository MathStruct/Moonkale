---
title: "Backlog Platform"
description: "Open work packages: Security, projects, publishing, CI and upkeep."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 23 | **Security issues** #15 (project-fs races, data loss), #18 (SSH), #20 (server batch) | `sources/project-fs`, `services/remote`, `server` | — | M (one per issue) | the issue's repro as a test, closed |
| 27 | **Status refresh**: [[Status]] still describes 2026-10-01 | docs | — | S | checked against the code |
| 26 | **CI breadth and flakes**: more browser suites in CI, the `stores` tree-row flake, `live-preview-long`'s noisy bound. WP-26 native CI addition (2026-10-17): advisory Windows/macOS platform tests and default distribution check implemented; first GitHub runs pending, see [[How to Write Tests]]. Cold-cache C++ builds have a 30-minute startup budget (2026-10-29), with a separate two-minute launched-backend limit and thread/log diagnostics; P-209 adds one bounded retry for inactivity only, isolated process cleanup and per-attempt logs/diagnostics after a separate 2026-10-16 stall just after tooling installation | `.github`, `packages/web/tests/e2e` | — | S | named suites in CI, three green runs in a row |
| 47 | **Security hygiene in CI** — implemented 2026-10-17, awaiting coordinator review: blocking Rust auditors with shared dated exceptions, all six JS lockfiles, 63 vendored hashes, two non-blocking nightly 60 s parser targets; P-212 first CI crash now contained at production Markdown boundaries with four regression seeds; 216 code-view and five agent tests pass with supported registry-write bypass; browser gates pending; the planned math normaliser still needs a target when built | `.github`, `deny.toml`, `tools`, standalone `fuzz/` | — | S | New Rust advisory/yank or high/critical npm advisory fails; existing findings explicitly deferred, no upgrades; [[Security]] |
| 25 | **Projects** (spec [[003]], R-40) and cross-source links (R-16) | shell, state store | — | L | per the spec |
| 29 | **Reader mode**, the server half: read-only sources, visitor caps, deep links | `server`, shell | — | M | a visitor without a token browses and queries a published folder |
| 40 | **Plot extension — quick look done 2026-10-31 (codex, validated by Claude); step 2 done 2026-11-18 (agy, finished and reviewed by Claude): source aggregation (PLT-11), `.plot.json` specs (PLT-04), SVG export** ([[Plotting Requirements]]): the quick look first (PLT-01 to 03, 06), then live plots (PLT-09): done 2026-11-18 (Claude) for file-backed SQL sources (tables and plots follow a growing CSV or SQLite run in place); the scrub cursor (LT-12) waits for WP-38's run records; PDF/PNG export needs a new dependency (Daniel) | a new extension, `editors/table` (Plot action) | — | M | a table result plots in one action; a selected point selects its row |

**Not scheduled, way later:** WP-28, a stripped-down **static reader** web version ([[Publishing Sources]], "Revisited 2026-10-14"). The full web version stays the web target. Nobody picks this up until Daniel schedules it.

## WP-26 structural-edits selection race (2026-10-17)

CI [39050073252 attempt 1](https://github.com/MathStruct/Moonkale/actions/runs/39050073252/attempts/1),
jobs 117446675535 (attempt 1) and 117449161202 (attempt 2) both passed the first five CodeMirror structural-edits steps, then
timed out in `selectNode` while beginning the move test after save/undo/redo.
A source/index graph refresh can replace the pinned test graph before its click.
The suite now waits for rendered frames and retries real pointer selection with
fresh index IDs and coordinates inside the existing 30-second bound; the exact
selected-node assertion remains. Local browser verification has not been run; three consecutive CI passes remain due.
Code-view unit tests can run with dioxus-code's supported `DOCS_RS=1` asset-generation
bypass in the read-only registry sandbox; normal browser asset generation still
requires a writable registry.
