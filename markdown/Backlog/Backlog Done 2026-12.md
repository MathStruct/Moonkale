---
title: "Backlog Done 2026-12"
description: Work packages (and finished slices of open packages) of December 2026 — date, commit, what was done, and how it was verified.
tags: [planning, backlog]
---
Finished work of December 2026, newest first. A slice of a package whose row stays open in [[Work Packages]] is listed here too, with what remains. Convention: [[Backlog]].

| WP | Done | Commits | What | Verified |
|---|---|---|---|---|
| — (Sophia review) | 2026-12-07 | a83a4f06, edd41f58, c071e6ae, df5782a8 | Gemini 4 Carbon review of Sophia, first triage: G-BUG-01 symmetric groups reordered (content-id normaliser 9, `sophialang-core@1`), G-BUG-09 DuckDB CTE guard, G-BUG-25 Julia include boundary; G-BUG-02…06 reproduced, Sophia B-097. Rest open: [[Review 2026-12-04 Gemini Carbon (external)]] | a failing test per finding first; Codex and GLM reviewed G-BUG-01; workspace tests 2070 passed, 0 failed |
| — (CI) | 2026-12-07 | 6b754a0e | The full CI run after the Sophia merge: wasm-bindgen-test-runner from the lockfile, the fuzz crate's `#[path]` module paths, RUSTSEC advisories (wasmtime 48.0.11, cookie, url, pin-project-lite) and dompurify 3.5.1, DuckDB 2.0's memory floor in Sophia's bounded-query test | GitHub Actions run 47720097777; Codex review |
