#overview

> What Sophia is now: built, partly built, and only designed. Checked against the repository on 2026-12-26; where this page disagrees with the repository, the repository wins. The history of this page up to that day is in [[Sophia Status Log 2026-12-26]].

## Next session

The queue is in [[Sophia Backlog]]: one section note per area, and the finished rows in [[Sophia Backlog Done 2026-12]]. The orchestrator gives out the task; without one, the first *planned* row whose needs are done. Decisions waiting for Daniel are *proposed* in [[Decisions]]. Open items of the external reviews are in [[Backlog Fable Review]] and [[Backlog Store Semantics]].

Legend: ✅ built and tested · ◐ partly built (the missing part is named) · 📝 designed only, no code

## Built

- ✅ **Identity and the normaliser**: `sophia-hash` and `sophialang-core`; the normaliser is `sophialang-core@1` ([[Specifications]], [[SPEC-003 Sophialang Core v0]]). No migration: Daniel decided no store needs keeping ([[SPEC-006 Worlds, Artifacts and Evidence]] §6).
- ✅ **sophialang as text**: `sophialang-syntax` reads and prints definitions in a Julia and a Rust profile and checks its own output ([[SPEC-005 Rendering Profiles]]). A `struct` is nominal, and generic functions and their methods have a text, methods of `+` and other built-ins included (B-123). Vectors have a text, `[a, b]` and `v[i]`, and matrices `reshape(v, m, n)` and `m[i, j]` ([[Array Values]]), and so have abstract types with `<:` and bounds, and type parameters of a `struct` or a `data` ([[Abstract Types]]). Missing: a bound is written and stored, but not enforced (B-115, step 3).
- ✅ **Store**: `sophia-store`, SQLite and redb by default, DuckDB and LMDB behind features (`Cargo.toml`); comparison in [[Database Comparison]].
- ✅ **Interface to Moonkale**: `sophia-interface` ([[SPEC-004 Moonkale Interface]]), with text edits and `propose_text` (`src/propose.rs`).
- ✅ **Folder store for Moonkale**: `replace_files`, `give_truth`, `collect_folder` and `text_source` in `sophia-store/src/folder.rs`; the store-truth rules of [[SPEC-010 Store-Truth Folders and Generated Files]] and [[SPEC-009 Moonkale Folder Store]].
- ✅ **Query language**: `sophia-query`, Datalog with a Julia-flavoured syntax ([[SPEC-007 Sophia Query Language]]).
- ✅ **Command line**: `sophia` in `sophia-cli` (`init`, `build`, `sample`, `gen`, `add`, `ingest-code`, `ingest-mm`).
- ✅ **Source files**: `sophia build` makes a store from a folder of `.sph` files and `sophialang.toml`, ids from full names (B-120, `sophia-build`; [[SPEC-012 Sophialang Source Files]], [[S-ADR-0013 sophialang source lives in files until the store takes over]]).
- ◐ **Ingestion** (`sophia-ingest`): Metamath, and Julia, Rust and Python code through Moonkale's normaliser. The support level of each language is in [[Languages]]; Metamath agrees with metamath.exe ([[Metamath Overview]]), Julia with Julia's method table ([[Julia Conformance]]).
- ✅ **Agent server** (`sophia-mcp`): Sophia's query and text-edit operations as MCP tools.

## Partly built or only designed

- ◐ **sophialang**: an interpreter runs it (`sophialang-eval`, B-127, B-131), with dispatch on all arguments, vectors and matrices; `sophia test` runs the tests of its first `std` in `sophia/lang/` (B-121, B-125). No compiler yet; `sophia freeze` (B-122) is planned ([[Backlog Sophialang]]).
- ◐ **Derived and store-truth folders**: built for Moonkale. Annotations are in the store (`annotations_of` and related methods in `sophia-store/src/backend.rs`); moving them with the truth ([[SPEC-010 Store-Truth Folders and Generated Files]] §7) was not checked in this pass.
- 📝 **Sharing a store-truth folder**: a text export is planned, not built ([[SPEC-011 Sharing a Store-Truth Folder]]).
- 📝 **A language for type systems**: the third part of sophialang ([[RQ-004 A Language for Defining Type Systems]]).
- ◐ **Result cache** for queries: option 2 of SP-014 is done (stale snapshots removed on a miss); option 3, an in-memory cache by default, is open ([[SP-014 The query result cache is never evicted]]).
- ◐ **Semantic experiments**: scripts and their results are in [[Semantic Boundary Experiments]] and [[Real Code Corpora]]; they are measurements, not features.

## Constraints

- No storage-layout change without Daniel's agreement (SR-126; [[Storage and Materialization]]).
- Identity changes are migrations ([[SPEC-006 Worlds, Artifacts and Evidence]] §6).
- Requirements come from Daniel ([[Requirements]]); open questions are in [[Research Questions]].
