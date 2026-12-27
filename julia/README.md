# moonkale-julia

Julia for [Moonkale](https://github.com/MathStruct/Moonkale): the crate **`moonkale-ext-lux`**, with three block libraries for Moonkale's flow editor, and the Julia package **`Moonkale.jl`**, with which a program sends its state while it runs ([below](#moonkalejl)).

The crate has:

- **Lux.jl** ([lux.csail.mit.edu](https://lux.csail.mit.edu)): layers (`Dense`, `Conv`, `MaxPool`, `Flatten`, `Dropout`, `BatchNorm`), activations, an input, a loss and an optimiser, with tensor-shape ports (a shape mismatch is a red wire), and code generation to a Julia file (`Lux.Chain(…)` plus a training scaffold) that runs with `julia model.jl`.
- **ModelingToolkit** (since v0.2.0): acausal, domain-typed components — Resistor, Capacitor, Inductor, Voltage, Ground; Mass, Spring, Damper, Fixed — and code generation to `circuit.jl`: `@named` components, one `connect` per net, `structural_simplify` and a solved ODE problem.

- **RxInfer** (since v0.4.0, Moonkale ADR-0022): a bipartite factor graph — variables (data makes one observed) and Beta, Bernoulli, Normal, Gamma and Poisson factors, each channel holding one variable — and code generation to `inference.jl`: an `@model` whose arguments are the observed variables, and an `infer` run that prints every latent posterior (exact message passing; mean-field when a factor has two latent inputs).
- **Symbols** (since v0.5.0, Moonkale ADR-0024): every kind draws as itself in the flow editor. ModelingToolkit parts are schematics (a resistor box, a capacitor's plates, ground's bars, a spring, a dashpot) with each pin at the end of its lead. RxInfer factors are framed plots of their densities. Since v0.6.0 every part also carries a caption: its value and unit (`1.0 Ω`), or a factor as written (`θ ~ Beta(2, 7)`).
- **A subsystem as one factor** (since v0.7.0, Moonkale ADR-0022 stage C): an RxInfer subsystem whose subflow has the role `factor` generates flattened: its variables carry a per-instance prefix (`noisy_1_τ`), and each boundary pin continues the variable wired to it outside, through any depth.
- **Plates and typed spaces** (since v0.8.0, Moonkale ADR-0032): a plate is a loop — its variables are indexed (`z[i]`), its factors run `for i in eachindex(y)` or `for i in 1:N` — so a latent per-instance variable (a hierarchical model) can be drawn once. Variables have a `space` and a `unit`; factor channels declare theirs (Normal's mean and draw share a unit, its variance is the square), and the editor refuses a mismatch. Lux and ModelingToolkit refuse plated blocks.

The Lux and ModelingToolkit generators understand **subflows** (since v0.3.0, Moonkale ADR-0021): an MTK subsystem flattens into the parent circuit, its components named per instance (`rc_filter_1_resistor_1`) and its boundary pins merging the inner and outer nets; a Lux subflow with one input and one output splices its layer path into the parent `Chain`.

It lived in the Moonkale repository as `packages/extensions/lux` until Milestone 18 (phase 6.4): it is what its author needs, and for everyone else an opt-in extension, so it is off by default and built only when asked for.

**Values on the flow** (since v0.9.0). A generated `inference.jl` also prints JSON lines (Moonkale's ADR-0035): after inference, one `step` per iteration with the posterior (`mean`, `var`) of every latent variable on its block and the free energy. Run it from a Moonkale terminal (or the flow's *Run* button) and the blocks show the values; the slider goes over the iterations. It needs no package beyond RxInfer. Variables inside a subsystem send nothing yet. The values arrive when inference has finished, not while it runs.

## Using it

Moonkale pulls it behind an off-by-default feature of its distribution:

```sh
# in the Moonkale repository
cd packages/desktop && dx serve --features julia      # or: cargo build -p desktop --features julia
cd packages/web && dx serve --features julia
```

then switch it on in **Settings → Extensions → Lux.jl library**; the flow editor's palette gets the Lux blocks, and **Generate** writes the Julia file. The generated Lux code needs `Lux`, `Optimisers`, `Zygote` and `Random` in your Julia environment, the circuit `ModelingToolkit`, `ModelingToolkitStandardLibrary` and `OrdinaryDiffEq`, the factor graph `RxInfer`; the extension itself has no Julia dependency.

## Moonkale.jl

A Julia package without dependencies outside the standard library (Julia 1.10 or newer). A program tells it what changed at each step, and it prints one JSON line for that, between whatever else the program prints. The lines are described in Moonkale's ADR-0035. **Moonkale does not show them yet**; its crate `moonkale-live` reads them.

```julia
using Moonkale

Moonkale.watch(kind = "rxinfer", title = "chain", seed = 7) do run
    for n in 1:100
        # … one step of the model …
        Moonkale.step!(run, n; scalars = (free_energy = F,), nodes = Dict("x" => (mean = m, var = v)))
    end
end
```

`Moonkale.jl/examples/chain.jl` is a whole program: `julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl`. Tests: `julia --project=Moonkale.jl -e 'using Pkg; Pkg.test()'`. It is not registered; add it with `Pkg.add(url = "https://github.com/MathStruct/moonkale-julia", subdir = "Moonkale.jl")`.

## Developing it

It depends on Moonkale's extension contract by **git tag** (`ext-api-YYYY-MM-DD`, today `ext-api-2026-11-19`; see Moonkale's `packages/ext-api/CHANGELOG.md`), so `cargo test` here builds against that tag. To work on both at once, point Moonkale's distribution at a local checkout (`[patch."https://github.com/MathStruct/moonkale-julia"]` in Moonkale's `Cargo.toml`).

Notes on the code: `lux.md`. License: MIT.
