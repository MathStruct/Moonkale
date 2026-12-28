#implementation

> For each method of a Julia package, what keeps it from being lowered to sophialang core, as far as its syntax shows. Source: `julia_lowering.rs`; rows for `LenticulumCore`: `julia_lowering.tsv`. Reading of the result: [[The Ladder to Lenticulum]] (B-118).
>
> Sources: [[Backlog Sophialang]] B-118; `sophialang_eval` for what runs today. code: `julia_lowering.rs`

```bash
cargo run -p sophia-ingest --example julia_lowering -- \
  Lenticulum.jl/lib/LenticulumCore.jl/src/LenticulumCore.jl > julia_lowering.tsv
```

The counts go to standard error, one row per method to standard output: file, line, function, blockers, names called that are not one of the evaluator's ten operators. The committed rows were made at Lenticulum.jl `56a7fa8`.

**What it reads.** Files are found by following literal `include`s ([[module]]). A method is a `function` with a body or a short definition `f(x) = …`, also under a macro. `struct`s, abstract types, constants and macro definitions are not methods.

**Type arguments.** The last table on standard error counts what the parameters ask of type arguments; its result is in [[SP-016 Dispatch on type arguments that are erased]].

**What it cannot see.** It reads syntax only, so it is a lower bound on the work:

- no types: `x * y` counts as the evaluator's `*` even when both are matrices;
- "several methods" counts methods of the same name **in this package**; a method added to a function of `Base` or another package once is not counted as dispatch;
- "a primitive or library call" is every other name the package does not define, whether it is a Julia builtin (`sqrt`) or a whole algorithm (`svd`);
- the `LinearAlgebra` names are a fixed list in the source; a lower-case owner in `a.b` is taken for a value (field access), a capitalised one for a module;
- functions made by `@eval` in a loop are not seen.

There is no lowering from Julia yet: the table says what one would have to handle, not what one refused.
