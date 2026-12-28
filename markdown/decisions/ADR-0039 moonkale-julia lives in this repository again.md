---
title: "ADR-0039 — moonkale-julia lives in this repository again"
tags: [adr]
status: accepted
date: 2026-12-27
---
**Status:** accepted 2026-12-27 (Daniel asked for it in the orchestrator's session; written by Claude). Changes where the code of [[Milestone 18 - Library Refactor]] phase 6.4 lives; the `julia` feature stays off by default.

## Context
The Julia libraries had their own repository, `MathStruct/moonkale-julia`, and each side pulled the other by git tag. A change to the flow model then needed four steps with two tags, and cloud sessions cannot create tags. WP-09 (Lenticulum) changes both sides together.

## Decision
The repository lives in `julia/`, added with `git subtree add` and its full history, from `23f21ecd` (version 0.9.0). The crate keeps its name, `moonkale-ext-lux`, and is a workspace member; `Moonkale.jl` is in `julia/Moonkale.jl`. No tag is needed between the two.

The folder stays self-contained: nothing outside it includes its files, and it uses only the crates that a repository of its own could pull by tag (`moonkale-ext-api`, `dioxus`). It may move out again.

The old repository is left as it is. Daniel decides what happens to it.

## Moving it out again
1. `git subtree split -P julia -b julia-split` gives a branch with the folder's history, which continues the old repository's.
2. Push that branch to the new repository.
3. There, put back a `Cargo.toml` that names its own edition, licence and `rust-version`, pull `moonkale-ext-api` by an `ext-api-…` tag, and restore a CI workflow (the old one is in the history before the move; the Julia job in this repository's `ci.yml` is the same).
4. Here, depend on it by git tag again, `[patch."https://github.com/MathStruct/Moonkale"]` its `moonkale-ext-api` to the local path, add the source to `deny.toml`, and take `julia` out of the workspace, `tools/check-deps.py`, `tools/ci-changes.py` and `ci.yml`.

## Consequences
- One pull request can change the contract and the libraries together.
- The workspace's tests and Clippy now cover the libraries; a change under `julia/` also runs `Moonkale.jl`'s tests on Julia 1.10 and 1.
- `Pkg.add` takes `subdir = "julia/Moonkale.jl"` of this repository.
