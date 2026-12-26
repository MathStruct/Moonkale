---
title: "Backlog Code Graph"
description: "Open work packages: The code graph and Sophia as its store (North Star)."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-19 | **Annotations layer:** typed annotations with provenance, shown as engine layers, including **proof** annotations (equivalence, implication, memory safety, safe concurrency) with their checker, the versions checked and stale state | planned | — | M | medium | [[Annotations]]; [[North Star]] §7; [[ADR-0031 Where annotations live]] | `moonkale-core` ★, ext-api, graph view | annotations on index nodes, toggled as layers |
| WP-20 | **A Datalog dialect** over graph sources: rules and queries, results lifted into nodes and edges, shown in the table and graph views. Goes better after WP-19 | planned | — | M | medium | LT-24 to LT-29 ([[Use Cases]]) | new crate, `Query::Text` dialect | rule queries over the index fixture |
| WP-21 | **Folder cache, custom module trees:** module naming follows conventional Rust file modules only; custom Cargo targets and `#[path]` trees are missing | partial | — | S | medium | [[ADR-0029 Sophia stores the code graph]]; [[Indexing]] | `services/index`, `services/content-id` | a fixture with a `#[path]` module and a custom target gets the right entity paths |
| WP-67 | **Cross-file moves from the graph view.** Rename across a folder and moves within a file are built, default-off ([[Rust Lossless Syntax and Patches]]) | partial | — | M | medium | [[ADR-0028 Files or the graph]] | `services/index`, `code-view`, `editors/graph` | a declaration moved to another file leaves every byte outside the edit unchanged |
| WP-30 | **Declarative rendering settings:** a `[render]` settings schema (keywords, index base, blocks, type annotations, macros, operators) and projections over typed nodes that parse back. A design note with the invertibility rules and the index-base case first; code needs a structure editor | proposed | WP-18, WP-19 | L (design first: S) | low | [[North Star]], "Proposal: declarative rendering settings" (Daniel, 2026-10-14) | settings schema, a projection crate, the code view | the schema, the invertibility rules and three worked examples (`fn`/`function`, 0/1-based index, collapsed macros) reviewed by Daniel |
| WP-54 | **Tools as actors:** provenance on derived data, derived data marked and stale, tool writes as proposals | planned | — | L | low | SW-40 to 45 ([[Shared Work]] §5) | `moonkale-core` ★ (provenance), the index, LSP, the flow libraries' codegen | a parser's symbols marked stale after an edit and fresh after the reparse; a codegen run reviewed as a proposal |
