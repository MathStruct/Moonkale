#plan #implementation

> What stands between `LenticulumCore` and sophialang core, by count, and the first function to run (B-118). The counts are from syntax; nothing was lowered or run.
>
> Sources: [[Adopting from Rattle, Qbiq and julia-in-lean]]; SR-115, SR-161. code: `crates/sophia-ingest/examples/julia_lowering.rs` ([[julia_lowering]])

Measured 2026-12-27 on [Lenticulum.jl](https://github.com/MathStruct/Lenticulum.jl) `56a7fa8`, `lib/LenticulumCore.jl`: 14 files, **484 methods of 294 functions**. The command and its limits are in [[julia_lowering]].

## Blockers

A method can have several. "Today" is the interpreter (`sophialang_eval`, B-127 and B-131 slice a): functions, `data`, structs, `match`, `let`, recursion, constants, generic functions with dispatch, and ten operators.

| methods | blocker | today |
|---|---|---|
| 280 | is one of several methods of its function | runs in sophialang (B-131 slice a); whether its rules match Julia's for these signatures is B-115 |
| 207 | calls a primitive or a library function | the 21 operations of [[prims]] run; other primitives have no meaning yet, library functions are not written |
| 155 | calls a function with several methods | as above |
| 138 | arrays (indexing, literals, ranges, `size`, `length`) | no array value, no `getindex` |
| 106 | `LinearAlgebra` | needs arrays and either kernels or foreign calls |
| 100 | field access | lowerable: `match` on the constructor |
| 88 | types as values (`zero(T)`, `eltype`, `isa`) | types are values since B-131 slice c; `eltype` works on a type that keeps its argument, `zero(T)` needs a method for one type ([[SP-016 Dispatch on type arguments that are erased]]) |
| 85 | tuples | lowerable: a `data` |
| 83 | strings (mostly in error messages) | strings exist; no operations on them |
| 68 | exceptions | none in the core; a result `data` or a decision in B-114 |
| 52 | early `return` | lowerable: rearrange into `match` |
| 44 | keyword, optional or vararg parameters | lowerable: more methods or a `data` |
| 44 | mutation (`a[i] = …`, `f!`) | none in the core; needs B-114 |
| 43 | broadcasting | lowerable over arrays once they exist |
| 42 | symbols | no symbol value |
| 30 | loops | lowerable: tail recursion, which runs |
| 29 | splat | with varargs above |
| 21 | closures | lowerable: functions are values |
| 13 | a local updated in place (`s += …`) | lowerable: an argument of the recursion |
| 8 | macros that are not hints (`@eval`) | expansion first |

35 methods have no blocker. They are mostly short functions that forward a call or return a value (`channels`, `ispure`, `as_belief`, `latentspace`, …), not numerics, so none is a useful first target. 76 more have one.

The names called most that are not in the package: `throw` (67 methods), `length` (58), `ArgumentError` (54), `in` (30), `values` (29), `===` (26), `getfield` (24), `map` (24), `isempty` (23), `float` (22), `sqrt` (16), `promote_type` (16).

## The first function (a recommendation)

`LinearAlgebra.logdet(C::SmallCholesky{T})` in `small_cholesky.jl`:

```julia
issuccess(C) || throw(LinearAlgebra.PosDefException(getfield(C, :info)))
U = getfield(C, :factors)
n = size(U, 1)
s = zero(T)
@inbounds for i in 1:n
    s += log(U[i, i])
end
return T(2) * s
```

It is real numerics that the package uses (`_precision_logdet`, then `logpartition`), it mutates nothing, and it has one loop and one accumulator. To run it, with `T` fixed to `Float64`:

| need | what is missing |
|---|---|
| `log` | runs: `@prim(log_float)`, wrapped in `sophia/lang/std/float.sph` |
| the matrix's size and diagonal | an array value with a length and an element read, or for a first run the diagonal as a `data` list, which runs today |
| the loop | nothing: a tail-recursive function |
| `getfield` of `info` and `factors` | nothing: `match` on the struct's constructor |
| the failure | a result `data` (`Ok` or `NotPosDef(info)`) until errors are decided |

So the smallest step was **one `Float64` primitive, `log`** (it runs), with the diagonal as a list; the next is an array value with `length` and `getindex`.

## The rungs after it (proposed)

1. `sqrt`, comparisons already there: `_well_conditioned_cholesky` (reads the diagonals of two matrices, returns early).
2. A first mutating kernel, `_small_potrf_u!`: the Cholesky factorisation itself. It needs B-114's answer on effects, or a lowering that returns a new matrix.
3. `_small_potrs_vec`: the triangular solves.
4. Above these kernels most of the package is methods of shared names, so the signatures have to be checked against Julia's dispatch (B-115).

## The next rung: an array value with `length` and `getindex`

What a session starting it needs, as of 2026-12-28. The design proposed for it: [[Array Values]].

- **The names exist, nothing behind them.** `getindex`, `length` and `map` are built-in functions of the language (`identity.functions` in `sophialang.toml`, `resolve.rs`); the interpreter gives "cannot be run yet" for all three (`code.rs`, `nominal`). The machine's `Value` has no array.
- **There is no array literal:** `length([1.0, 2.0])` stops in the parser ("expected an expression (found `[`)"). So an array needs either syntax or a way to make one from what parses, such as from a `std.list.List`; that choice, and the type's name, go to the orchestrator first. A type the program knows by id changes what ids can name ([[SPEC-012 Sophialang Source Files]] §3).
- **Julia counts from 1;** `std.index.Index` stores the offset from the first element (`sophia/lang/std/index.sph`, B-042). `getindex` should take an `Index`, or say why not.
- **A new built-in of fixed arity** goes where the primitives did: a variant of `Node` (`code.rs`) and of `Head` (`machine.rs`), and an arm in `partial` and `takes_erased`. Its bounds: `Limits::values` counts every element (`grow`).
- **`VERSION`** (`sophialang_eval.rs`) goes up with any change of result or step count; two tests pin it (`tests/eval.rs`, `tests/prims.rs`). Other sessions raise it too: take the next number after merging `dev`.
- **A new primitive** is a row of `PRIMS` with an arm of `apply`, a line in `prim_oracle.jl` and a new table ([[prim_oracle]]), the names in [[SPEC-003 Sophialang Core v0]], and two digests.
- **The full Sophia tests take about 13 minutes** here; `set_oriented::duckdb::tunings_agree` alone takes about three.
- **The first target** stays `logdet` above, on the diagonal: `i = 1:n`, a tail-recursive sum of `log`, times 2.
