---
title: "Backlog Done 2026-12"
description: Work packages (and finished slices of open packages) of December 2026 — date, commit, what was done, and how it was verified.
tags: [planning, backlog]
---
Finished work of December 2026, newest first. A slice of a package whose row stays open in [[Work Packages]] is listed here too, with what remains. Convention: [[Backlog]].

| WP | Done | Commits | What | Verified |
|---|---|---|---|---|
| 74 | 2026-12-23 | `fix(sources): a quote in a comment no longer hides a write` | **The read-only gate skips comments** (issue #47, [[Audit 2026-12-22]] finding 1). `risk.rs` reads a text once per syntax of its dialect (SQLite, Turso, DuckDB/Postgres, MySQL; Cypher with and without nested comments) and keeps the riskiest answer. This also closes the same trick with `[…]`, backticks, `$$…$$`, `E'…'`, nested comments, and Cypher's `--` pattern taken for a comment. Second line for Turso: `PRAGMA query_only` on every reading connection, and a text query whose compiled program opens a write transaction is refused, because `SELECT nextval(…)` and `setval(…)` write | core tests for every statement of the issue and the variants; Turso tests on disk through the gate, past the gate and for sequences; Ladybug refuses the hidden `DELETE` and `LOAD FROM` |
