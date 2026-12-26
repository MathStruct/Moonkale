# Sophia inside Moonkale

Read the root AGENTS.md first. It governs branches, pull requests and the gates; Sophia's work goes to `dev` like all other. Sophia and sophialang are Moonkale's backend and the store of a new programming language, developed in this repository. Run Cargo from the Moonkale root. Paths below are relative to sophia/ unless marked otherwise.

Start with `vault/Sophia Status.md` and the assigned task in `vault/Backlog/Sophia Backlog.md`. When finished, move the task's row to the month's done log in your pull request; the orchestrator writes the status handover.

## Evidence and scope

- Treat a claim in a note as unverified unless a test, a measurement or a check against an
  independent implementation in the repository backs it. Check before you build on it.
- When you find something wrong (a stale number, a note that overstates a result, a test that
  does not test what it says), fix it or say so plainly. Do not work around it silently.
- Do not add claims you have not checked. A number goes into a note with the command that
  produced it; anything else is labelled as a proposal, an expectation or a conjecture.
- State support for a language by level (parsed, normalised, resolved, lowered, executable,
  verified: `vault/Languages/Languages.md`), never as "percent of definitions with ids".

## Identity, storage and integration

Use the workspace copy of `packages/services/content-id` at the repository root. Test affected languages against shared golden fixtures and check downstream ingestion, query results and history replay. For storage changes compare equivalent operations and failures across affected backends.

**Check against an oracle.** A claim about another language or tool is checked against that
tool: metamath.exe for Metamath (`sophia-mm-check`), Julia's own method table for Julia
(`examples/julia_conformance.rs`). Classify each fact as known, approximated, left open or
wrong; every "wrong" is a bug to fix or report.

**Identity is sacred.** Anything that changes a content id (an encoding, a normaliser, hashing)
is a migration (SPEC-006 §6) and needs a version bump. Physical storage may change freely.

**Measure before changing storage.** Document first (`vault/Storage and Materialization/`), then
change the layout with Daniel's agreement (SR-126).

## Verification

Run the root checks plus applicable Sophia jobs in the root CI workflow. Use its current package list for locked all-feature tests and Clippy. Run the integration tests below when the boundary changes.

```sh
cargo test -p moonkale-sources-sophia --locked
cargo test -p moonkale-index --features sophia --test history_replay --locked
```

For browser storage, use the workflow's matching wasm-bindgen runner and SQLite wasm_read and wasm_deep tests. For experiments use `nix develop ./sophia` or `nix develop ./sophia#lean` from the root.

- Corpora and large stores live in `$SOPHIA_CORPORA`, never in the repository.
- `/tmp` on the author's machine is a 16 GB RAM disk: do not put builds, stores or corpora there.
- Sophia's code is Rust only (S-ADR-0004). Scripts that measure another language's tools
  (`experiments/`, `crates/sophia-ingest/tests/julia-semantics/methods.jl`) are in that language.

## Working conventions

**A note beside every source file.** A new `x.rs` gets `x.md`; a change updates it. List new files
in `vault/Design/Code Map.md`.

**Requirements come from Daniel.** Record what he asked, with the date, in
`vault/Requirements/Requirements.md` (SR-nn). External reviews he forwards are triaged in a
`vault/Research/Review … (external).md` note: each point, whether it was right, what was done.
Your own proposals are marked as proposals; decisions (`S-ADR-nnnn`) stay `proposed` until he
accepts them. Problems go in `vault/Problems/` (SP-nnn) and the Problem Log. Self-contained open
questions that come up while implementing or discussing the theory go in
`vault/Research Questions/` (RQ-nnn, from the template), stated so they can be worked on alone.
Keep `vault/Sophia Status.md` current.

**Vault notes.** A tag line, a summary in a blockquote, then `> Sources:` (papers, then `code:`).
Wikilinks resolve by note name, so note names are unique across folders (language pages carry
the language's name: `Julia Name Resolution`).
