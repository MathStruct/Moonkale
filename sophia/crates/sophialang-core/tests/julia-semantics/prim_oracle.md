#implementation

> What real Julia gives for each operation of [[prims]]. Source: `prim_oracle.jl`; its output `prim_oracle.tsv` (Julia 1.13.1) is committed and `tests/prims.rs` compares `apply` with it.
>
> Sources: [[Backlog Sophialang]] B-113. code: `prim_oracle.jl`

```bash
nix develop ./sophia -c julia --startup-file=no \
  sophia/crates/sophialang-core/tests/julia-semantics/prim_oracle.jl > prim_oracle.tsv
```

(`nix develop` prints its own lines first on standard output; keep the file from `# Julia` on.)

- **Julia's side** is `Core.Intrinsics` (`add_int`, …, `sqrt_llvm`) and `Base.log`; a `log` below zero is checked to throw `DomainError` and recorded as NaN.
- **Integers, all 8-bit operands:** one FNV-1a digest of the 256 results per operation and first operand, so a difference names both.
- **Rows:** eight special `Int64` values in all pairs and 100 random inputs per integer operation; 21 special floats (signed zeros, infinities, NaNs, subnormals, the largest, neighbours of 1) in all pairs, and random bit patterns and magnitudes.
- **How equal is equal:** the same bits; any NaN equals any NaN, except for `neg_float`; `log_float` may differ by 1 unit in the last place: that is a property of the comparison, the meaning is libm's bits ([[prims]]). The script uses only Julia's standard library and needs no network, and the tests need no Julia.

**Not covered:** 16 and 32 bit integers (the code is the same for every width), and other machines than x86-64.
