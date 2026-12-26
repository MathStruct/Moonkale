#overview #planning

> The backlog tasks finished in December 2026, moved here from [[Sophia Backlog]] when closed.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

| id | task | closed | commit | verified |
|---|---|---|---|---|
| B-109 | One minimum Rust version for the workspace (1.95, `workspace.package`), [[Code Map]] repaired, no ambiguous wikilink left (issue #45); the contributor guide and README links fixed with it | 2026-12-26 | the pull request "stocktaking" of WP-27 | `cargo +1.95.0 check --workspace --all-targets --locked`; a link and name scan of both vaults |
| B-102 | The first normaliser change (`sophialang-core@0` to `@1`): write the migration of SPEC-006 §6, or record that no store needs keeping (issue #53) | 2026-12-26 | the merge of `sophia-review-gemini-triage` | Daniel decided: no migration, no store needs keeping. Recorded in [[SPEC-006 Worlds, Artifacts and Evidence]], §6's status |
| B-107 | The query worker, `sophia-mcp`, `sophia-cli` and `sophia-bench` (issues #40 and #41, G-BUG-21 to 24) | 2026-12-26 | the merge of `claude/wonderful-babbage-suxg3y` | a failing test per finding, then tests and Clippy with `--all-features` for the four crates; `cargo check --target x86_64-pc-windows-gnu -p sophia-query -p sophia-mcp`; verdicts in [[Review 2026-12-04 Gemini Carbon (external)]] |
