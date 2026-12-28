# Julia for Moonkale (`julia/`)

Julia for [Moonkale](https://github.com/MathStruct/Moonkale): the crate **`moonkale-ext-lux`**, with four block libraries for Moonkale's flow editor, and the Julia package **`Moonkale.jl`**, with which a program sends its state while it runs ([below](#moonkalejl)).

The crate has:

- **Lux.jl** ([lux.csail.mit.edu](https://lux.csail.mit.edu)): layers (`Dense`, `Conv`, `MaxPool`, `Flatten`, `Dropout`, `BatchNorm`), activations, an input, a loss and an optimiser, with tensor-shape ports (a shape mismatch is a red wire), and code generation to a Julia file (`Lux.Chain(…)` plus a training scaffold) that runs with `julia model.jl`.
- **ModelingToolkit** (since v0.2.0): acausal, domain-typed components — Resistor, Capacitor, Inductor, Voltage, Ground; Mass, Spring, Damper, Fixed — and code generation to `circuit.jl`: `@named` components, one `connect` per net, `structural_simplify` and a solved ODE problem.

- **RxInfer** (since v0.4.0, Moonkale ADR-0022): a bipartite factor graph — variables (data makes one observed) and Beta, Bernoulli, Normal, Gamma and Poisson factors, each channel holding one variable — and code generation to `inference.jl`: an `@model` whose arguments are the observed variables, and an `infer` run that prints every latent posterior (exact message passing; mean-field when a factor has two latent inputs).
- **Symbols** (since v0.5.0, Moonkale ADR-0024): every kind draws as itself in the flow editor. ModelingToolkit parts are schematics (a resistor box, a capacitor's plates, ground's bars, a spring, a dashpot) with each pin at the end of its lead. RxInfer factors are framed plots of their densities. Since v0.6.0 every part also carries a caption: its value and unit (`1.0 Ω`), or a factor as written (`θ ~ Beta(2, 7)`).
- **A subsystem as one factor** (since v0.7.0, Moonkale ADR-0022 stage C): an RxInfer subsystem whose subflow has the role `factor` generates flattened: its variables carry a per-instance prefix (`noisy_1_τ`), and each boundary pin continues the variable wired to it outside, through any depth.
- **Plates and typed spaces** (since v0.8.0, Moonkale ADR-0032): a plate is a loop — its variables are indexed (`z[i]`), its factors run `for i in eachindex(y)` or `for i in 1:N` — so a latent per-instance variable (a hierarchical model) can be drawn once. Variables have a `space` and a `unit`; factor channels declare theirs (Normal's mean and draw share a unit, its variance is the square), and the editor refuses a mismatch. Lux and ModelingToolkit refuse plated blocks.

**Lenticulum.** A fourth library builds factor graphs for [Lenticulum.jl](https://github.com/MathStruct/Lenticulum.jl): scalar variables, Gaussian priors, linear-Gaussian factors (`y = A x + b`, with noise) and sums, with plates and edge directions. It generates `model.jl`, which runs belief propagation sweep by sweep, prints every latent marginal and sends each sweep's `mean` and `var` to Moonkale (a marginal nothing has reached yet is `NaN`/`Inf`). Each step also has the messages Mycelium keeps on every wire, both ways (`edges`, keyed `sender>receiver`; a message that says nothing yet is left out), and each factor's part of the Bethe free energy (`energy` on its block). A factor with a one-way wire towards its variable has none, and the run says so once. A plate of more than 16 replicas sends neither, and a step stops before Moonkale's line limit of 1 MiB. Its factors' answers are exact. It needs Lenticulum.jl, Mycelium and LuxCore in the Julia environment. A run that has not converged after 200 sweeps says so. Subsystems and vectors are not generated yet.

The Lux and ModelingToolkit generators understand **subflows** (since v0.3.0, Moonkale ADR-0021): an MTK subsystem flattens into the parent circuit, its components named per instance (`rc_filter_1_resistor_1`) and its boundary pins merging the inner and outer nets; a Lux subflow with one input and one output splices its layer path into the parent `Chain`.

It lived in the Moonkale repository as `packages/extensions/lux` until Milestone 18 (phase 6.4): it is what its author needs, and for everyone else an opt-in extension, so it is off by default and built only when asked for.

**Values on the flow** (since v0.9.0). A generated `inference.jl` also prints JSON lines (Moonkale's ADR-0035) while RxInfer runs: through RxInfer's callbacks, one `step` after each iteration with the posterior (`mean`, `var`) of every latent variable on its block and the free energy. An exact model has one iteration, a mean-field one 30. A value the program cannot write is left out with a warning, once per variable; it never stops the inference. A variable inside a subsystem is sent under its path of block ids (`sub_1/x`). Run it from a Moonkale terminal (or the flow's *Run* button) and the blocks show the values; the slider goes over the iterations. It needs RxInfer 6 or later (tried with 6.4.0) and no other package: the program writes the lines itself, so it runs whether or not `Moonkale.jl` is installed.

## Using it

Moonkale pulls it behind an off-by-default feature of its distribution:

```sh
# in the Moonkale repository
cd packages/desktop && dx serve --features julia      # or: cargo build -p desktop --features julia
cd packages/web && dx serve --features julia
```

then switch it on in **Settings → Extensions → Lux.jl library**; the flow editor's palette gets the Lux blocks, and **Generate** writes the Julia file. The generated Lux code needs `Lux`, `Optimisers`, `Zygote` and `Random` in your Julia environment, the circuit `ModelingToolkit`, `ModelingToolkitStandardLibrary` and `OrdinaryDiffEq`, the factor graph `RxInfer`; the extension itself has no Julia dependency.

## Moonkale.jl

A Julia package without dependencies outside the standard library (Julia 1.10 or newer; drawing a graph needs what Mycelium needs, 1.12). A program tells it what changed at each step, and it prints one JSON line for that, between whatever else the program prints. The lines are described in Moonkale's ADR-0035. Run the program from a Moonkale terminal or the flow's *Run* button and Moonkale shows the values on its flow (the crate `moonkale-live` reads the lines).

```julia
using Moonkale

Moonkale.watch(kind = "rxinfer", title = "chain", seed = 7) do run
    for n in 1:100
        # … one step of the model …
        Moonkale.step!(run, n; scalars = (free_energy = F,), nodes = Dict("x" => (mean = m, var = v)))
    end
end
```

`Moonkale.jl/examples/chain.jl` is a whole program: `julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl`. Tests: `julia --project=Moonkale.jl -e 'using Pkg; Pkg.test()'`. It is not registered; add it with `Pkg.add(url = "https://github.com/MathStruct/Moonkale", subdir = "julia/Moonkale.jl")`.

### A graph built in Julia, opened in the flow editor

`Moonkale.write_flow` writes a `Mycelium.FactorGraph` as a `.flow.json` for the Lenticulum library above. It works once `Mycelium` is loaded (and `Lenticulum` with `LuxCore`, for its factors); `Moonkale.jl` itself still depends on neither.

```julia
using Moonkale, Mycelium, Lenticulum
ps, st = LuxCore.setup(rng, g)
Moonkale.write_flow("chain.flow.json", g; ps)   # A and b of each linear factor come from ps
```

- **Plates** are drawn once, the observed values of all replicas as the variable's `data`. A plate that cannot be drawn so (its replicas differ, or an edge added outside reaches into it) is drawn replica by replica, and the call says why.
- **A data factor** becomes its variable's `data`, not a block.
- **A factor without a block** (another factor type, vectors, learnt noise, a sum of other than two unit terms) is not left out. It is a block named after its Julia type, with its wires; the editor marks it as an unknown kind, and the call lists it in `not_drawn` with the reason. Such a flow generates no program until the block is replaced.
- What the flow cannot say (a message rule other than belief propagation, frozen or detached parts, a plate weight) is listed in `notes`.

The flow is a copy: changes made in the editor do not reach the Julia code that built the graph.

`Mycelium` and `Lenticulum` are not registered, so `Pkg.test()` leaves out `test/mycelium.jl`, which compares what Julia writes with the flows in `test/fixtures/` (the Rust test `tests/julia_flow.rs` reads those). Run it in an environment with `Moonkale.jl`, `Mycelium`, `Lenticulum`, `LuxCore`, `Random` and `Test`: `julia --project=<env> julia/Moonkale.jl/test/runtests.jl`. Tried with Julia 1.13.4 and Lenticulum `e5881a5`; `MOONKALE_WRITE_FIXTURES=1` writes the fixtures anew.

## Developing it

This folder was the repository `MathStruct/moonkale-julia` and lives in Moonkale again (ADR-0039, which says how to move it out). The crate is a member of Moonkale's workspace and builds against the `moonkale-ext-api` beside it: `cargo test -p moonkale-ext-lux`. Julia's tests: `julia --project=julia/Moonkale.jl -e 'using Pkg; Pkg.test()'`.

Notes on the code: `lux.md`. License: MIT.
