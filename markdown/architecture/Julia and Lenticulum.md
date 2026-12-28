---
title: "Julia and Lenticulum.jl — the goal behind Moonkale"
description: Why Moonkale exists — a graphical editor for Lenticulum.jl's factor graphs, where a diagram stays a diagram — and how Julia fits without touching the core - the depot as a read-only source, the Lux.jl flow editor, a Simulink-like ModelingToolkit editor, all in a separate repository and never in the standard web build.
tags: [architecture, julia, lenticulum, goals, design]
---
From `Prompt16` (2026-09-20). Most people do not use Julia; Daniel does, and **the reason Moonkale exists is [Lenticulum.jl](https://github.com/MathStruct/Lenticulum.jl)** ([theory vault](https://mathstruct.org/Lenticulum.jl/dev/vault/)) — an *implicit* machine-learning library that learns relations instead of functions, whose models are **factor graphs**: bipartite, undirected, cyclic, with named channels whose polarity (input or output) is chosen at use time, run by message-passing schedules until they converge. Such a model is a large graph of interconnections, and the founding premise is:

> [!quote] A diagram stays a diagram
> Something that *is* a diagram is never presented to a human as a declarative text file. JSON is fine — it is a tree of statements, people read trees. A factor graph is not a tree; a page of `connect(...)` declarations is to the model what raw RDF is to the graph behind it. The file on disk is a serialisation for git, diff and agents; the **editor is the interface**.

Nobody has suffered enough with TensorFlow or PyTorch to build a drag-and-drop network editor, because a feed-forward DAG survives as text. A factor graph of a metabolomics model, the current state of a SLAM problem, or a market model does not. That is what Moonkale is for; everything else in this vault is the editor that has to exist around it. Further specification of Lenticulum's editor comes later; this page records the goal and what it already implies.

## Position of Julia in Moonkale
- **Not in the core package.** Everything Julia-specific lives in `julia/` ([[ADR-0039 moonkale-julia lives in this repository again]], [[Extension Catalogue]]) as opt-in extensions; the core never links a Julia toolchain and builds without it.
- **Not in the standard web build.** Julia-WASM exists but is not part of Moonkale's web client; on the web, Julia things run through the server (which may have Julia) exactly as the terminal and LSP do.
- **The flow editor stays core**; Julia libraries (Lux, MTK, Lenticulum) are contributions to it, or — for Lenticulum — a sibling editor sharing its infrastructure.

## 1. The Julia depot as a read-only source
A Julia project is `Project.toml` + `Manifest.toml`; its dependencies live in `~/.julia/packages/<Pkg>/<slug>/` (registry packages, versioned by slug), in `dev` paths (`~/.julia/dev/…` or anywhere, for `Pkg.develop`), and in the stdlib of the running Julia. Wanted: open a folder with a `Project.toml` and Moonkale **adds the resolved dependency tree as a read-only source** — every package's `src/`, `docs/`, `README.md` browsable, indexed (symbols, docstrings, links) and searchable, never editable (the depot is content-addressed; editing it is a bug).

Design: a **`julia-depot` source** (family `Folder`, `capabilities.write = false`, `read_only` shown as the lock — [[Projects and Sources]]) built from `Manifest.toml` (`deps`, `git-tree-sha1`, `version`, `path`, `repo-url`) resolved against `JULIA_DEPOT_PATH` (default `~/.julia`), with one root per package, named `Pkg v1.2.3`. Stdlib comes from the Julia install (`Sys.STDLIB`, found via `julia -e` once, cached). The index treats it like any folder; the graph shows the project's `using` edges into it; search ranks project files above depot files. Desktop and server only (the phone has no depot). Changes to `Manifest.toml` re-resolve the source.

## 2. Editors, from the simplest to the goal

| model | shape | editor | status |
|---|---|---|---|
| **Lux.jl** | a DAG of layers with tensor-shaped ports | the flow editor with the Lux block library — build a network, generate `model.jl` | *exists* (`moonkale-ext-lux` in `julia/`, opt-in and behind the `julia` feature; running the generated model through the terminal with errors linked to blocks is the open half — [[Flow Editor]]) |
| **ModelingToolkit.jl** | acausal components with physical ports; `connect` is symmetric (no direction), systems nest | a **Simulink-like** editor: component blocks with unit-typed ports, undirected connections, hierarchical subsystems (double-click to enter), parameters and initial conditions in the block, `@named` + `connect` codegen and `structural_simplify` errors linked back to the diagram | planned as the second flow library; needs the flow editor to learn undirected ports and nested subgraphs |
| **Lenticulum.jl / Mycelium.jl** | a **factor graph**: variables (wires with no content) and factors (everything with content — data, priors, losses, optimisers are nodes too), named channels, **polarity chosen when used**, cycles allowed, message-passing schedules, beliefs and energies as state | **the goal**: a graphical factor-graph editor and viewer — see below | not started; specification incoming |

## 3. The Lenticulum editor — what the goal already implies
Two halves that the flow editor does not have and the graph view half has:

**Editing** (structure): variables and factors as two node kinds (bipartite: the editor refuses factor–factor and variable–variable wires); channels as named ports on a factor that carry *no direction* until a polarity is chosen for a run; factor libraries as contributions (LenticulumCore's linear-Gaussian factors, ImplicitLayers, VariationalDiffusion, Adversarial — one library per package, mirroring `lib/`); Lux models wrap as factors (LuxCore) so the Lux library is reused inside a factor; hierarchical grouping (a sub-graph as one factor); a schedule as an overlay, not a node (which messages, in which order); export to Julia as a serialisation nobody has to read, and import from a running Julia session.

**Viewing** (state): the same graph with **live state** — beliefs on variables, energies/free energy on factors, message flow per schedule step — streamed from a Julia process into Moonkale and drawn on the graph engine (the [[Graph View]]: wgpu, Barnes–Hut, and the coarse tier of the [[Case Selector]] for graphs that are large); a time axis to scrub a schedule or a training run. This is the "watching big factor graphs" requirement, and it is a *viewer* problem more than an editor problem: rendering a metabolomics model, the factor graph of a SLAM state, or a market model must be fluent at the sizes those have.

What that needs from Moonkale, concretely — each a piece of existing machinery pointed at Julia:
1. A **companion Julia package** (`Moonkale.jl`, in `julia/`) that serialises a Mycelium factor graph and streams beliefs/energies over a local socket (JSON lines, later binary) — Moonkale's side is a **live graph source** (`Source` with `WATCH`, `SourceEvent::NodeChanged`) that the graph panel already knows how to redraw incrementally.
2. The flow editor generalised: undirected ports, bipartite constraints, nested subgraphs, port polarity as a per-run property — the MTK editor needs the first three anyway, so MTK is the stepping stone to Lenticulum.
3. The graph view's coarse tier and picking buffer for graphs past 100k nodes ([[Case Selector]]).
4. A document type (`*.lenticulum.json` or the entity log as the store — [[ADR-0012 Two histories]]) whose text form exists for git and agents but is never the UI.

## WP-09: what Lenticulum.jl is today, and the plan (2026-12-26)

Read at `MathStruct/Lenticulum.jl` `e5881a5`. A small linear-Gaussian graph, a plate and a sweep-by-sweep run were tried with Julia 1.13.4 ([[Development]] says how to get both in a cloud session).

### What it can already do

- **Build** (`Mycelium`): `GraphBuilder`, then `variable!(b, name, space)`, `factor!(b, name, factor; rule, params)`, `connect!(b, factor, channel, variable; direction)`, `plate!(b, name, n) do p, i … end`, and `build`. `validate` checks channels and directions.
- **Run:** `LuxCore.setup(rng, g)` gives parameters and states; `infer!(g, schedule, ps, st)` gives the marginals, a `ConvergenceReport`, the states and the message store. Schedules: tree (exact, one sweep), flooding, forward-backward, residual, hybrid. `bethe_free_energy` and `factor_free_energies` give energies per factor and per variable.
- **Factors** (`Lenticulum`): linear-Gaussian, Gaussian prior, nonlinear, linear and hard constraints, split, sum and function factors, switching and regime factors, likelihoods. Data, priors and losses are factors too. `VariationalDiffusion` adds relations queried in any direction.
- **Look at a graph:** only `show`, one line (`FactorGraph(3 variables, 4 factors, 6 edges; χ=1, tree, cyclic)`). There is **no export**: no JSON, DOT or drawing. The nodes and edges are plain fields (`g.variables`, `g.factors`, `g.edges`, `g.plates`), so a serialiser is short and has to be ours.

### Where it differs from what our pages assume

| assumed | in Lenticulum | what follows |
|---|---|---|
| Observed is a property of a variable (ADR-0022 §4) | Data is a factor on the variable (`DataFactor`, emitting only) | Codegen turns a variable's `data` into a `DataFactor`. The document need not change |
| Channels carry no direction until a run chooses a polarity (§3 above) | A direction belongs to the **edge**: `Bidirectional` (default), `Emitting` (factor to variable only), `Absorbing`. Polarity is worked out per message | The flow model's `Wire` needs a direction, stated from the factor's side whichever way the wire was dragged |
| A schedule is an overlay (LT-11) | A schedule is an argument of `infer!`; each factor also has a message rule (belief propagation, mean field, EP, mixture reduction) | The rule is a factor parameter. The schedule is a choice of the run; its overlay stays with WP-38 |
| Variables have a typed space (ADR-0032) | `space` is free text for Lenticulum; sizes come from the factors, and a variable is usually a vector | The first library uses scalars (size 1). Vector sizes come later |
| Plates (ADR-0032) | `plate!` unrolls into nodes named `y[1]`, `y[2]`, … with tied parameters. It takes the outer builder only: **no nested plates** | Codegen writes `plate!`, refuses nested plates, and folds `y[i]` back onto block `y` in run values |
| Parameters sit on the factor | Parameters are a separate tree (`ps`), keyed by factor name. `GaussianFactor` takes `init_weight`, `init_bias` and `noise` | A block's `A`, `b` and `noise` become those arguments |
| A live graph source from a Julia process (§3 above) | Since ADR-0035 and ADR-0036 a run's values already reach the flow from its terminal | What is missing is only the **structure** of a graph built in Julia (LT-04). Proposed: write it as a `.flow.json` (WP-09d), with no new source |

A run has no per-sweep callback, but `init(problem, schedule; maxsweeps = 1)` followed by repeated `solve!` steps a flooding schedule one sweep at a time, with the marginals readable between. That is what a generated program loops over to send `step` lines.

### Packages

| id | task | needs | size | done when |
|---|---|---|---|---|
| WP-09a | **Edge directions in the flow model.** `Wire.direction` (`emitting`, `absorbing`; absent is both), allowed where the factor kind says `directed` (a new `BlockKind` field, so existing libraries compile and offer nothing). `validate` refuses it elsewhere. The editor sets it on a wire and draws the arrowhead. A short amendment to [[ADR-0022 Bipartite factor graphs]] | — | S | a direction is set, saved, reloaded and drawn; old files are unchanged byte for byte |
| WP-09b | **Lenticulum library and codegen** (opt-in): variable (with data), Gaussian prior, linear-Gaussian factor, sum of two; plates; `model.jl` that builds the graph, infers, prints marginals and, if `Moonkale.jl` is installed, sends ADR-0035 lines per sweep | 09a | M | a chain with data, drawn as a flow, generates a program whose marginals match a dense solve |
| WP-09c | **Built, run and drawn, end to end:** an opt-in browser suite that generates the chain, runs it with real Julia from the *Run* button (WP-10) and checks the values on variables and factors | 09b | S | the suite passes here; it is skipped where `julia` or Lenticulum is missing |
| WP-09d | **A graph built in Julia, opened in the flow editor:** an extension of `Moonkale.jl` for `Mycelium` that writes a `.flow.json`, plates folded back, and names every factor it cannot draw instead of dropping it | 09b | M | a graph with a plate, built by code, opens, lays out and matches its node and edge counts |

| id | files | can be tested without Julia packages |
|---|---|---|
| WP-09a | `ext-api/src/flow.rs` ★, `ext-api/CHANGELOG.md`, `editors/flow` (panel, locales, `flow.md`) | yes, all of it (Rust tests, a browser suite with a test library) |
| WP-09b | `julia/`: `src/lenticulum.rs`, `src/lenticulum_codegen.rs`, `lib.rs`, README. `distribution/src/lib.rs`, [[Extension Catalogue]] | partly: the generated text against expected files; not that it runs |
| WP-09c | `packages/web/tests/e2e/` | no |
| WP-09d | `julia/`: `Moonkale.jl/ext/`, `Project.toml`, tests | no |

WP-09a changes `ext-api` (a new field on `Wire` breaks code that writes the struct in full, as tests in `julia/` do). The folder builds against the contract beside it ([[ADR-0039 moonkale-julia lives in this repository again]]), so 09b needs no tag. Since Julia packages do install in a cloud session, "no" above means it needs them, not that it cannot be tested.

### For WP-09c and WP-09d (2026-12-28)

09a and 09b are built. The library is `julia/src/lenticulum.rs` (`dev.moonkale.ext-lenticulum`, behind the `julia` feature) and the generator `lenticulum_codegen.rs`, whose unit tests hold the expected program's lines.

- **What `model.jl` does:** data on a variable becomes a `DataFactor`; factors are named `prior_1`, `linear_1`, `sum_1` (a variable may have the same name). It runs a flooding schedule one sweep at a time, at most 200, and sends one `step` per sweep with `mean` and `var` on the variables' block ids, only on the outer flow and not for plated variables' `y[i]`. A marginal that nothing has reached is `NaN`/`Inf`. A run that does not converge prints so and puts the same text in `end`'s `message`. Factors' energies and the wires' messages followed with WP-38 (below).
- **Not generated yet:** subsystems, vector variables, nested plates.
- **Julia in a cloud session:** Julia 1.12/1.13 comes with `nix develop ./sophia`. `pkg.julialang.org` is refused: set `JULIA_PKG_SERVER=""`. Lenticulum is not registered: add the repository `MathStruct/lenticulum.jl` to the session (tested at `e5881a5`), then in a new project `Pkg.develop` the paths `lib/LenticulumCore.jl`, `lib/Lenticulum.jl`, `lib/Mycelium.jl`, `lib/MyceliumLearning.jl` and `lib/ImplicitSolvers.jl`, and add `LuxCore`.
- **09c:** copy the shape of `packages/web/tests/e2e/rxinfer.mjs` (serve with `SERVE_FEATURES=julia`; `RX_ENV` names the Julia project there, so take a variable of its own for Lenticulum's, and skip the run step without it). The direction control is `.mk-flow-direction`, shown when one wire of a directed factor is selected; it sits in the toolbar's overflow menu when the window is narrow. Wires are drawn with right angles, and a change is on disk only after Ctrl+S.

**09c is built** (`packages/web/tests/e2e/lenticulum.mjs`, opt-in; its entry in the suites' README says how to make the Julia project). It draws the chain, gives the prior's wire a direction, saves, reloads, generates `model.jl`, runs it from *Run* and compares the values at x0 and x1 with a dense solve (since WP-38 also the factors' energies and the messages on the wires). Without Julia or Lenticulum everything but the run is checked, and the last line says so. It found one fault: `x` of a Linear-Gaussian, being the first channel, was drawn on the right and `y` on the left, so a chain's wires ran back over each other. The library's symbols now anchor what a factor relates on the left and what it gives on the right.

**09d is built** (2026-12-28). `Moonkale.write_flow(path, g; ps)` writes a Mycelium graph as a `.flow.json` (`julia/README.md` says how). Choices made, each the smaller one:

- A file, written once; no live source and no way back into the Julia code (LT-04's override of an instance stays open).
- A factor the library cannot draw is a block of an unknown kind, `mycelium/<Type>`, with its wires, and its name and the reason in `params`. The editor marks it, so it is seen there as well as in Julia's warning. No new block kind and no change to the flow model.
- A `DataFactor` is its variable's `data`, the reverse of what the generator does.
- A plate that cannot be folded is drawn replica by replica, with the reason.
- The blocks are placed in columns by distance from a prior, plates below; the editor's *Layout* is there for better.

Later, outside WP-09: diffusion relations (`VariationalDiffusion`), switching and regime factors, vector variables, factors with any number of channels, learning (`MyceliumLearning`) with learnt values on the captions.

### Questions

*The orchestrator took the recommendations of 1, 3 and 4 (2026-12-26): they are about order and can be changed later. Question 2 is Daniel's.*

1. **Which factors first?** Recommended: linear-Gaussian only. Their answers are exact and can be checked against a dense solve. Diffusion relations, Lenticulum's distinctive part, come next, once drawing and running work.
2. **May WP-09b and 09d change `moonkale-julia`, with new tags there and in Moonkale?** Recommended: yes.
3. **Is a written `.flow.json` enough for graphs built in Julia**, in place of the live graph source of this page's §3? Recommended: yes. Live values already arrive by terminal lines; a source can follow if a graph changes while it runs.
4. **Which Lenticulum does generated code target**, the registry's snapshot or the development branch? Recommended: the development branch, with the tested commit written into the generated file's header, until Lenticulum makes releases.

## WP-38: what the programs send while they run (2026-12-28)

| program | a step | on blocks | inside subsystems | on wires |
|---|---|---|---|---|
| RxInfer (`inference.jl`) | each iteration, from RxInfer's callbacks (one if the model is exact) | `mean`, `var` of latent variables; free energy of the run | yes, by path | no |
| Lenticulum (`model.jl`) | each sweep | `mean`, `var` of latent variables; `energy` of each factor | the generator takes no subsystems | yes, both directions |
| Lux, ModelingToolkit | none | — | — | — |

The RxInfer program needs RxInfer 6 or later: its callbacks take one event, and the free energy has one (`on_free_energy_update`). Tried with RxInfer 6.4.0 and Julia 1.13.1. It writes the lines itself, like Lenticulum's, and does not load `Moonkale.jl`: one way to send is enough, and the program runs without the package. What that costs: the `start` line says no `environment`, `seed` or `params`, so a run's record does not have them (LT-13).

Seen in the app (2026-12-28): a mean-field flow with two subsystem instances, started with the flow's *Run* button with the real RxInfer, showed the beliefs on the blocks, went back through its 30 iterations with the slider and showed the inner variables inside a subsystem. That check was by hand: the `rxinfer` suite runs the program outside the app.

**Still missing:**

- **Messages on wires from RxInfer** (LT-12, [[Messages on Wires]]): RxInfer 6 reports each message rule it calls (`after_message_rule_call`), but the generator has to say which wire a factor node's interface is, through the plate loops, and choose which of the many messages of an iteration to send.
- **Values on factors from RxInfer** (LT-10): it has events for each term of the free energy (`after_factor_bound_free_energy`).
- **Subsystems in Lenticulum:** the generator refuses them.
- **Lux and ModelingToolkit** send nothing.

### Lenticulum's messages and energies (2026-12-28)

After each sweep `model.jl` reads Mycelium's message store and each factor's part of the Bethe free energy, and sends them with the marginals in one `step`.

- **Messages** are keyed `sender>receiver` by block ids, with `#channel` on the factor's end where two wires join the same two blocks. Both directions are sent where the edge has them; a one-way wire has one. A message that says nothing yet (none, or flat) is not sent, so a wire shows one once it has arrived. A data factor is no block, so nothing of it is shown; the message of an observed variable to its factor is (`var` 0). Only messages that changed are sent again.
- **Energies** are `energy` on the factor's block, scalarised. They are computed factor by factor, not with `factor_free_energies`: that refuses the whole graph once one prior or relation has a one-way wire towards its variable, because Mycelium defines no energy for it (LP-014). Only that factor goes without one, and the run says so once.
- **In a plate** a wire carries `mean[i]`, `var[i]`, a factor `energy[i]`. A plate of more than 16 replicas sends neither, and the program says so in a comment.
- **On a large graph** a `step` stops at 1,000,000 bytes, under ADR-0035's line of 1 MiB: the marginals first, then energies, then messages; what is left out is counted in one warning. Moonkale's window of 8 MiB then reaches back fewer sweeps.
- A value that cannot be written is left out with one warning, and an interrupt still stops the run (`moonkale_try`, shared with the RxInfer program).
- [[Messages on Wires]] proposed that a program send no messages unless asked. `model.jl` sends them: its sweeps are at most 200 and the size is bounded as above. A switch can follow if the steps kept on a large graph are too few.

Tried with Julia 1.13.4 and Lenticulum `e5881a5`. A recorded run of the chain is a test of `moonkale-live` (`fixtures/lenticulum-chain.out`), its values worked out without Lenticulum.

## Not decided
The wire format between Julia and Moonkale (JSON lines first); whether the factor-graph document is a flow-editor document with a stricter schema or its own; how a schedule is authored (overlay vs. a second, small DAG); what "large" is for a factor graph in practice (measure with Lenticulum's own examples once they exist).

A Julia REPL with rich output comes cheapest through IJulia in the [[Notebook Editor]].

**The full requirement set (2026-10-14)** is [[Lenticulum Frontend Requirements]]: LT-01 to LT-23, from three use cases (LLM internals, omics, markets).

Related: [[Core Languages]] (Julia is a core language: grammar, LanguageServer.jl, REPL), [[Extension Catalogue]] (`julia/`), [[Flow Editor]], [[Graph View]], [[Case Selector]], [[Projects and Sources]] (read-only sources).
