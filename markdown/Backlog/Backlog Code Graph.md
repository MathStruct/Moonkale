---
title: "Backlog Code Graph"
description: "Open work packages: The code graph and Sophia as its store (North Star)."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 19 | **Annotations layer** ([[Annotations]]): typed annotations with provenance, shown as engine layers, including **proof** annotations (equivalence, implication, memory safety, safe concurrency) with their checker, the versions checked and stale state ([[North Star]] §7) | `moonkale-core` ★, ext-api, graph view | — | M | annotations on index nodes, toggled as layers |
| 20 | **A Datalog dialect** over graph sources: rules and queries, results lifted into nodes and edges, shown in the table and graph views | new crate, `Query::Text` dialect | 19 helps | M | rule queries over the index fixture |
| 21 | **Folder cache, custom module trees** (follow-up of the Sophia folder cache, [[ADR-0029 Sophia stores the code graph]]): module naming follows conventional Rust file modules only; custom Cargo targets and `#[path]` trees are missing ([[Indexing]]) | `services/index`, `services/content-id` | — | S | a fixture with a `#[path]` module and a custom target gets the right entity paths |
| 67 | **Cross-file moves from the graph view** ([[ADR-0028 Files or the graph]]; rename across a folder and moves within a file are built, default-off, [[Rust Lossless Syntax and Patches]]) | `services/index`, `code-view`, `editors/graph` | — | M | a declaration moved to another file leaves every byte outside the edit unchanged |
| 30 | **Declarative rendering settings** ([[North Star]], "Proposal: declarative rendering settings"): a `[render]` settings schema (keywords, index base, blocks, type annotations, macros, operators), and projections over typed nodes that parse back. First as a design note with the invertibility rules and the index-base case worked out; code only after WP-18/19 give typed nodes | settings schema, a projection crate, the code view | 18, 19; a structure editor | L (design first: S) | design: the schema, the invertibility rules, and three worked examples (`fn`/`function`, 0/1-based index, collapsed macros) reviewed by Daniel |
| 54 | **Tools as actors** ([[Shared Work]] §5, SW-40 to 45): provenance on derived data, derived marked and stale, tool writes as proposals | `moonkale-core` ★ (provenance), the index, LSP, the flow libraries' codegen | 21 helps | L | a parser's symbols marked stale after an edit and fresh after the reparse; a codegen run reviewed as a proposal |

WP-30 waits for a structure editor.
