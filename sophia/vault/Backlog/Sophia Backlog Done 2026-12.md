#overview #planning

> The backlog tasks finished in December 2026, moved here from [[Sophia Backlog]] when closed.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

| id | task | closed | commit | verified |
|---|---|---|---|---|
| B-102 | The first normaliser change (`sophialang-core@0` to `@1`): write the migration of SPEC-006 §6, or record that no store needs keeping (issue #53) | 2026-12-26 | the merge of `sophia-review-gemini-triage` | Daniel decided: no migration, no store needs keeping. Recorded in [[SPEC-006 Worlds, Artifacts and Evidence]], §6's status |
| B-107 | The query worker, `sophia-mcp`, `sophia-cli` and `sophia-bench` (issues #40 and #41, G-BUG-21 to 24) | 2026-12-26 | the merge of `claude/wonderful-babbage-suxg3y` | a failing test per finding, then tests and Clippy with `--all-features` for the four crates; `cargo check --target x86_64-pc-windows-gnu -p sophia-query -p sophia-mcp`; verdicts in [[Review 2026-12-04 Gemini Carbon (external)]] |
| B-104 | `Record::verify`, `Store::verify` and `check_components` check that a component's members agree (issue #26) | 2026-12-26 | the merge of `claude/wonderful-babbage-suxg3y` | failing tests first (`sophia-hash`, the conformance suite on all four backends), then the gates of the pull request; no content id changes |
| B-106 | The backends agree at the edges, the folder store's edge cases and the rest of the DuckDB guard (issues #32, #33 and #34) | 2026-12-26 | the merge of `claude/wonderful-babbage-suxg3y` | a failing test per finding first, except the timer race (fixed by reading); verdicts in [[Review 2026-12-04 Gemini Carbon (external)]] |
