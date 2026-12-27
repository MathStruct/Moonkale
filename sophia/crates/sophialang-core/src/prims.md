#implementation

> The table of built-in operations (`Term::Prim`): names, types, meanings, and a Rust reference function, `apply`, compared with real Julia. Source: `prims.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]] §3; [[Adopting from Rattle, Qbiq and julia-in-lean]] 6 and 17; [[Backlog Sophialang]] B-113. code: `prims.rs`

- **21 operations:** integer `add`, `sub`, `mul`, `neg` and six comparisons; on `Float64` the four arithmetic operations, `neg`, four comparisons, `sqrt` and `log`. Enough for the first rung of [[The Ladder to Lenticulum]].
- **Total:** every operation gives a value for every operand of its types. Integers wrap; `sqrt_float` and `log_float` give NaN below zero, where Julia's `sqrt` and `log` throw.
- **The same bits on every machine:** every NaN that arithmetic, `sqrt` or `log` gives is `NAN_BITS` (`neg_float` only flips the sign bit), and `log_float` is `libm::log`, fdlibm's algorithm in Rust, not the platform's. A test holds a digest of all float results; a new version of `libm` that changes a bit fails it. The NaN is chosen on the integer bits: written with `is_nan()`, an optimised wasm32 build kept the processor's NaN, which the debug tests did not show. Measured 2026-12-27: debug and release on x86-64 and a release wasm32 build give the same digest (the wasm run was by hand; CI runs only the first).
- **No shifts and no division of integers yet.** When added, each gets a value for every operand (shifts by the width or more, division by zero, the least integer by -1) stated in the table.
- **Integers** have one width per application, 8 to 64 bits; signedness belongs to the operation. The core's literals are 64-bit; the narrower widths are for the exhaustive comparison and for later types.
- **Who runs them:** the interpreter ([[sophialang_eval]]). The checker ([[sophialang_check]]) takes primitive types from its caller, and [[config]] holds a tree's declared types to this table. A changed meaning needs a new interpreter `VERSION`.
- **Identity:** a `Prim` is hashed by its name, so the table changes no id. Changing what a listed name means would change what stored terms mean without changing their ids, so it has to count as a normaliser change.
- `UNSTATED` lists the names used in sources that have no meaning yet (`load_int64`, `launch`).

The comparison with Julia: [[prim_oracle]].

## Open (2026-12-27)

- **One type per name in a tree:** `identity.prims` declares one signature, so a tree cannot use `add_int` on both `Int64` and `UInt64`. The interpreter takes either.
- **The next rung of [[The Ladder to Lenticulum]]** is an array value with `length` and `getindex`; neither runs.
- **No integer division, shifts or conversions**, and no `exp`.
- **The wasm32 bit check is not in CI**; it was run by hand (above).
- **The operators (`+`, `<`, …) are not compared with Julia** ([[sophialang_eval]]); only the primitives are. Their `Float64` NaN is the processor's, not `NAN_BITS`: a test that prints one could differ between machines.
