---
title: "Backlog Flow and Julia"
description: "Open work packages: The flow editor, live runs and Lenticulum: the near-term driver."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-09a | **Edge directions in the flow model:** `Wire.direction`, set on a wire and drawn as an arrowhead, where the factor kind allows it | partial: built in [PR 109](https://github.com/MathStruct/Moonkale/pull/109) | — | S | high | [[Julia and Lenticulum]], *WP-09*; LT-06 | `ext-api/flow.rs` ★, `editors/flow` | a direction is set, saved, reloaded and drawn; old files stay the same byte for byte |
| WP-09b | **Lenticulum library and its code generation,** linear-Gaussian factors first | partial: built in [moonkale-julia PR 5](https://github.com/MathStruct/moonkale-julia/pull/5) | WP-09a | M | high | [[Julia and Lenticulum]], *WP-09* | `julia/`, `distribution` | a chain with data generates a program whose marginals match a dense solve |
| WP-09c | **Built, run and drawn:** a browser suite with real Julia, from the *Run* button | planned | WP-09b | S | high | [[Julia and Lenticulum]], *WP-09* | `packages/web/tests/e2e` | the values stand on variables and factors; skipped where Julia is missing |
| WP-09d | **A graph built in Julia opens in the flow editor,** written as a `.flow.json` | planned | WP-09b | M | medium | [[Julia and Lenticulum]], *WP-09*; LT-04 | `julia/` (`Moonkale.jl`) | a graph with a plate opens with all its nodes and edges |
| WP-38 | **Live runs, the rest:** Moonkale's side is built. What is left is in the Julia half, which moves into this repository (ADR-0039): RxInfer's callbacks connected to `Moonkale.jl`, values inside subsystems and messages sent by the programs. | partial | — | L | high | LT-10, 12, 13 ([[Lenticulum Frontend Requirements]]); [[ADR-0034 Run records]] to [[ADR-0037 Runs are recorded by an extension]] | moonkale-julia, `editors/flow`, `services/live` | an RxInfer run streams beliefs onto the graph and scrubs |
| WP-45 | **Statistical logic programs in the flow model:** relation and rule kinds, lifted and ground expansion, derivation graphs, a query box | planned | WP-20 | L | medium | LT-24 to LT-29 ([[Lenticulum Frontend Requirements]]) | `ext-api/flow.rs` ★, `editors/flow`, the Datalog dialect | a small weighted program answers a query with its proof graph |
| WP-39 | **Debugger:** a DAP service and an opt-in debug panel, after the model debugger | planned | WP-38 | L | low | [[Debugger Requirements]] (a user asked, 2026-10-14) | new `services/dap`, a new extension, code editor decorations | breakpoint, step and inspect in Rust and Julia |

What the generated programs send, for WP-38: one line per message as in [[ADR-0035 What a running model sends]], keyed by the block's id; the list per library is in [PR 93](https://github.com/MathStruct/Moonkale/pull/93). RxInfer's does since `moonkale-julia` PR 2 (2026-12-26), after inference; Moonkale gets it with that repository's next tag (Daniel). Lux and ModelingToolkit send nothing yet.

Julia, RxInfer and Lenticulum install in the cloud sessions by way of Nix and GitHub ([[Development]]).
