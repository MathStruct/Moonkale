---
title: "Backlog Flow and Julia"
description: "Open work packages: The flow editor, live runs and Lenticulum: the near-term driver."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-38 | **Live runs, the rest:** RxInfer's and Lenticulum's programs send beliefs while they run. Left ([[Julia and Lenticulum]], *WP-38*): RxInfer's messages on wires and energies (Lenticulum's are sent), subsystems in the Lenticulum generator, and values from Lux and ModelingToolkit | partial | — | L (split) | medium | LT-10, 12, 13 ([[Lenticulum Frontend Requirements]]); [[ADR-0034 Run records]] to [[ADR-0037 Runs are recorded by an extension]] | `julia/` | an RxInfer or Lenticulum run shows its messages on the wires |
| WP-45 | **Statistical logic programs in the flow model:** relation and rule kinds, lifted and ground expansion, derivation graphs, a query box | planned | — | L (split) | medium | LT-24 to LT-29 ([[Lenticulum Frontend Requirements]]) | `ext-api/flow.rs` ★, `editors/flow`, the Datalog dialect | a small weighted program answers a query with its proof graph |
| WP-39 | **Debugger:** a DAP service and an opt-in debug panel, after the model debugger | planned | WP-38 | L | low | [[Debugger Requirements]] (a user asked, 2026-10-14) | new `services/dap`, a new extension, code editor decorations | breakpoint, step and inspect in Rust and Julia |

What the generated programs send, for WP-38: one line per message as in [[ADR-0035 What a running model sends]], keyed by the block's id; the list per library is in [PR 93](https://github.com/MathStruct/Moonkale/pull/93). RxInfer's does after each iteration, and Lenticulum's after each sweep. Lux and ModelingToolkit send nothing yet.

Julia, RxInfer and Lenticulum install in the cloud sessions by way of Nix and GitHub ([[Development]]).
