---
title: "Backlog Flow and Julia"
description: "Open work packages: The flow editor, live runs and Lenticulum: the near-term driver."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 38 | **Live runs** (LT-10, 12, 13): `Moonkale.jl`, a live source, run records (a core service, shared with WF-02) | moonkale-julia, a new run-record service, `editors/flow` | 08 | L (split: run records / Julia side / drawing). **Design:** [[ADR-0034 Run records]] (accepted). **Run records built 2026-12-25** in `moonkale-state` (`runs.rs`). **Both ends of the line built 2026-12-25**: `Moonkale.jl` (in moonkale-julia) prints a run's state, `packages/services/live` keeps the recent steps and writes the record ([[ADR-0035 What a running model sends]], accepted). **Drawing and scrubbing built 2026-12-25:** a run in a Moonkale terminal shows its values at the blocks of its flow, with a slider over its steps ([[ADR-0036 A run is found in a terminal]], accepted). **The record built 2026-12-25:** the opt-in Runs extension keeps every run a terminal shows and lists them ([[ADR-0037 Runs are recorded by an extension]], accepted). **A recorded run on its flow and two runs side by side built 2026-12-26** (LT-13). Next: values inside subsystems and messages on wires, the scrub cursor in plots (WP-40); and RxInfer's callbacks connected to `Moonkale.jl`, which needs RxInfer installed (Julia's package server was not reachable from the cloud session of 2026-12-25) | an RxInfer run streams beliefs onto the graph and scrubs |
| 10 | **Run a model from the editor**: Julia process, progress, results back as nodes | moonkale-julia, `editors/flow`, terminal service | 08 | M | mtk/rxinfer "Run" buttons with results in the panel |
| 09 | **Lenticulum library**: edge directions, its codegen, a live graph source from a Julia process | moonkale-julia, `ext-api/flow.rs` ★ | 08 | L | a Lenticulum model built, run and drawn |
| 45 | **Statistical logic programs in the flow model** (LT-24 to LT-29): relation and rule kinds, lifted/ground expansion, derivation graphs, a query box | `ext-api/flow.rs` ★, `editors/flow`, the Datalog dialect (WP-20) | 37, 20 | L | a small weighted program answers a query with its proof graph |
| 39 | **Debugger**: a DAP service and an opt-in debug panel ([[Debugger Requirements]]), after the model debugger | new `services/dap`, a new extension, code editor decorations | 38 (model debugger first) | L | breakpoint, step and inspect in Rust and Julia |

RxInfer's callbacks connected to `Moonkale.jl` (WP-38) need `pkg.julialang.org`, which the cloud sessions do not reach.
