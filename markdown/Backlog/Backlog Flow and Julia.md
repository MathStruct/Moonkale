---
title: "Backlog Flow and Julia"
description: "Open work packages: The flow editor, live runs and Lenticulum: the near-term driver."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-38 | **Live runs, the rest:** values inside subsystems and messages on wires, RxInfer's callbacks connected to `Moonkale.jl`. The scrub cursor in plots is WP-40 | partial | — | L | high | LT-10, 12, 13 ([[Lenticulum Frontend Requirements]]); [[ADR-0034 Run records]] to [[ADR-0037 Runs are recorded by an extension]] | moonkale-julia, `editors/flow`, `services/live` | an RxInfer run streams beliefs onto the graph and scrubs |
| WP-09 | **Lenticulum library:** edge directions, its codegen, a live graph source from a Julia process | planned | — | L | high | [[Julia and Lenticulum]]; [[Lenticulum Frontend Requirements]] | moonkale-julia, `ext-api/flow.rs` ★ | a Lenticulum model built, run and drawn |
| WP-45 | **Statistical logic programs in the flow model:** relation and rule kinds, lifted and ground expansion, derivation graphs, a query box | planned | WP-20 | L | medium | LT-24 to LT-29 ([[Lenticulum Frontend Requirements]]) | `ext-api/flow.rs` ★, `editors/flow`, the Datalog dialect | a small weighted program answers a query with its proof graph |
| WP-39 | **Debugger:** a DAP service and an opt-in debug panel, after the model debugger | planned | WP-38 | L | low | [[Debugger Requirements]] (a user asked, 2026-10-14) | new `services/dap`, a new extension, code editor decorations | breakpoint, step and inspect in Rust and Julia |

What the generated programs should send, for WP-38: one line per message as in [[ADR-0035 What a running model sends]], keyed by the block's id; the list per library is in [PR 93](https://github.com/MathStruct/Moonkale/pull/93). It needs a change and a new tag in `MathStruct/moonkale-julia` (Daniel's go-ahead).

WP-38's RxInfer part needs `pkg.julialang.org`, which the cloud sessions do not reach.
