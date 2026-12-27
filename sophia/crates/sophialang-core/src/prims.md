#implementation

> The table of built-in operations (`Term::Prim`): names, types, meanings, and a Rust reference function, `apply`, compared with real Julia. Source: `prims.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]] §3; [[Adopting from Rattle, Qbiq and julia-in-lean]] 6 and 17; [[Backlog Sophialang]] B-113. code: `prims.rs`

- **21 operations:** integer `add`, `sub`, `mul`, `neg` and six comparisons; on `Float64` the four arithmetic operations, `neg`, four comparisons, `sqrt` and `log`. Enough for the first rung of [[The Ladder to Lenticulum]].
- **Total:** every operation gives a value for every operand of its types. Integers wrap; `sqrt_float` and `log_float` give NaN below zero, where Julia's `sqrt` and `log` throw.
- **Integers** have one width per application, 8 to 64 bits; signedness belongs to the operation. The core's literals are 64-bit; the narrower widths are for the exhaustive comparison and for later types.
- **Nothing runs them yet:** the interpreter ([[sophialang_eval]]) still refuses `@prim`, and the checker ([[sophialang_check]]) takes primitive types from its caller.
- **Identity:** a `Prim` is hashed by its name, so the table changes no id. Changing what a listed name means would change what stored terms mean without changing their ids, so it has to count as a normaliser change.
- `UNSTATED` lists the names used in sources that have no meaning yet (`load_int64`, `launch`).

The comparison with Julia: [[prim_oracle]].
