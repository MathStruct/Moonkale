---
title: "Backlog Code Graph"
description: "Open work packages: The code graph and Sophia as its store (North Star)."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-20 | **A Datalog dialect** over graph sources: rules and queries, results lifted into nodes and edges, shown in the table and graph views. The engine and the graph's facts are built; left is the dialect in the query panel | partial | — | M | medium | LT-24 to LT-29 ([[Use Cases]]) | new crate, `Query::Text` dialect | rule queries over the index fixture |
| WP-85 | **The rest of the module tree's links:** the in-memory graph (`graph.rs`, used when the code graph's source is `in-memory` or the cache is unavailable, and in builds without `sophia`) and reference resolution in `extract/` still follow the file convention; they miss `#[path]` modules, custom targets, `main.rs` beside `lib.rs`, `self::`/`super::` imports and test, example and bench targets. Imports in the folder cache are done (WP-85, [[Backlog Done 2026-12]]) | planned | — | S | low | [[Indexing]] | `services/index` (`graph.rs`, `extract/`) | a use of a `#[path]` item is linked in the in-memory graph and in the fixture of WP-21 |
| WP-67 | **Cross-file moves from the graph view.** Rename across a folder and moves within a file are built, default-off ([[Rust Lossless Syntax and Patches]]) | partial | — | M | medium | [[ADR-0028 Files or the graph]] | `services/index`, `code-view`, `editors/graph` | a declaration moved to another file leaves every byte outside the edit unchanged |
| WP-30 | **Declarative rendering settings:** a `[render]` settings schema (keywords, index base, blocks, type annotations, macros, operators) and projections over typed nodes that parse back. A design note with the invertibility rules and the index-base case first; code needs a structure editor | proposed | WP-18, WP-19 | L (design first: S) | low | [[North Star]], "Proposal: declarative rendering settings" (Daniel, 2026-10-14) | settings schema, a projection crate, the code view | the schema, the invertibility rules and three worked examples (`fn`/`function`, 0/1-based index, collapsed macros) reviewed by Daniel |
| WP-54 | **Tools as actors:** provenance on derived data, derived data marked and stale, tool writes as proposals | planned | — | L | low | SW-40 to 45 ([[Shared Work]] §5) | `moonkale-core` ★ (provenance), the index, LSP, the flow libraries' codegen | a parser's symbols marked stale after an edit and fresh after the reparse; a codegen run reviewed as a proposal |
