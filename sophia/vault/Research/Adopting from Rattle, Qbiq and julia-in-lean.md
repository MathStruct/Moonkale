#comparison #reference

> Three projects published at the end of 2026 have already worked out things Sophia plans: **Rattle** with its proof assistant **AnTT** (Anthropic), **Qbiq**, and **julia-in-lean**. Daniel (2026-12-26): what they figured out need not be figured out twice. This note goes through them as [[Adopting from Unison]] did: what is adopted, later, or not, and the backlog row that carries it. Read from the repositories, nothing was run.
>
> Sources: [anthropics/rattle](https://github.com/anthropics/rattle) `3237c149`, Apache-2.0 (`antt/docs/parallelism.md`, `packaging.md` §4, `printing-what-was-built.md` §3, `export-format.md`, `native-extensions.md`, `overview.md`; `rattle/docs/THREAT_MODEL.md`); [Volland/qbiq](https://github.com/Volland/qbiq) `9e71252`, **no licence file** (`docs/adr/`, `openspec/specs/`); [MilesCranmer/julia-in-lean](https://github.com/MilesCranmer/julia-in-lean) `de862b5`, Apache-2.0 (`README.md`, `julia-base/JuliaLean/src/`); [Lenticulum.jl](https://github.com/MathStruct/Lenticulum.jl) `cf39398` (`lib/Lenticulum.jl/src/precompile.md`, `benchmark/README.md`)

## What each one is

- **Rattle:** a Rust-like language whose contracts and proofs are written in AnTT, a cubical type theory with a small kernel. It compiles to x86-64 through backends proved in AnTT. A research preview, not maintained. Its sources are files built by Bazel; content hashes serve the cache, not identity.
- **Qbiq:** a cubical language with algebraic effects. Only the design exists (32 ADRs, nine capability specs); no code. Without a licence, take ideas and cite them, copy no text.
- **julia-in-lean:** models of Julia Base in Lean 4, written by hand after the source and compared with real Julia, with 8 838 registered properties (7 072 proven, 745 refuted, 1 021 open). It includes Julia's C code for subtyping, specificity and method lookup.

None of them has Sophia's centre: a definition's identity as the hash of its structure, in a store that several languages share. They are strongest where Sophia has least: checking, caching a verdict, effects, and Julia's exact behaviour.

## From Rattle and AnTT

| # | Their design | Decision | Reason | row |
|---|---|---|---|---|
| 1 | **The printer reads its own output back** and compares; what is read as something else is left out or marked, never printed silently | **adopt** | B-097 was a list of cases where our text silently meant something else. `export` does not check today | B-110 |
| 2 | **A verdict keeps a trace of what was read**: the interface hash of everything mentioned, the body hash of only what was unfolded. It is reused while the trace matches | **adopt, with M4** | sharper than "any dependency's id changed", since a Sophia id changes with every dependency. It fits facts with recorded inputs (SPEC-001 §8, SR-54) | B-111 |
| 3 | The hazard they name: a memo shared between definitions hides reads, so a trace is incomplete and a stale verdict is reused | **adopt as a rule** of 2 | easy to get wrong and unsound | B-111 |
| 4 | **Definitions are abstract unless marked**; `unfolding f` opens one where it is needed (after Gratzer et al., *Controlling unfolding in type theory*) | **later**, for the dependent checker | it makes 2 effective: editing a proof re-checks only what unfolds it | B-112 |
| 5 | **Two kernels**, a fast one and a slow, separately verified one, and an export so an outside checker can judge | **later** | matches SPEC-006 §5: the checker is named in the evidence, "checked" is no global flag | B-112 |
| 6 | **A native operation ships with a definition** that says what it means; the machine version must agree with it, and their contract lists what a breach costs | **adopt** for `Prim` | sophialang's `Prim(op)` has a name and no stated meaning | B-113 |
| 7 | A **threat model** that lists the trusted parts and the known holes | **adopt** when the first checker runs | extends [[Trusted Computing Base]] | B-112 |
| 8 | Contracts on a mid-level IR; the front end from source to IR is trusted | **not adopted** as it stands | in Sophia the stored core term *is* the program, so the statement can be about it directly | — |
| 9 | Cubical type theory as the core | **not adopted** now | SPEC-003's core stays. Univalence speaks to equivalences between types ([[Equivalence and Witnesses]]), so it belongs to [[RQ-004 A Language for Defining Type Systems]] | — |

## From Qbiq

| # | Their design | Decision | Reason | row |
|---|---|---|---|---|
| 10 | **Effects on computations only**, not on every function type; a computation with an empty row *is* the plain value | **decide before the interpreter** | SPEC-003 §8 reserves this boundary; [[Effects Memory and Resources]] still puts the row on the judgement. The interpreter needs one answer | B-114 |
| 11 | **Non-termination is an effect with explicit delay steps**, so evaluation inside the checker always ends | **decide with 10** | lets Julia-like loops and a dependent checker share one language | B-114 |
| 12 | Strict, left-to-right order written into the core by one translation | **decide with 10** | Julia's order too | B-114 |
| 13 | One tree node per operation (free monad) at run time | **not adopted** | too slow for numeric code; the meaning can stay, the compiled form cannot | — |
| 14 | No machine integers, floats or mutable references in v1 | **not adopted** | Lenticulum is made of them | — |
| 15 | Requirements as scenarios that gate a milestone | nothing to do | "done when" and the conformance suites do this | — |

## From julia-in-lean

| # | Their design | Decision | Reason | row |
|---|---|---|---|---|
| 16 | **Julia's subtyping, specificity and method tables in Lean** (`subtype_c`, `gf_c`, `typemap_c`, `jltypes_c`; about 23 000 lines, citing the C source line by line) | **adopt as a reference** for sophialang's dispatch | the hardest part of being Julia-like, already transcribed. Real Julia stays the oracle; their test of the dispatch part against Julia is not in the repository | B-115 |
| 17 | **Compare with real Julia before proving anything**, exhaustively for 8-bit integers (656 896 rows), at random elsewhere | **adopt** | the cheapest way to know that `Prim`s mean what Julia means | B-113 |
| 18 | **A registry of properties**: source of the promise, status, theorem or counterexample with a script that reproduces it on real Julia | **adopt as evidence** | a real, large case for SPEC-006: the claims are about a hand-written *model*, and the evidence has to say so | B-116 |
| 19 | **128 of 130 first memory-safety proofs were empty**: they assumed what they should show, and the kernel accepted them | **adopt the lesson** | "checked" says nothing about whether the statement is the right one. Evidence needs a separate review of the statement | B-116 |

"Do the same with sophia" can mean two things. Properties of *sophialang* definitions belong in the store as evidence (B-116). A Lean model of *Sophia itself* would start with the normaliser, where the review found two symmetric-group bugs; that is worth it once the normaliser stops changing, and has no row yet.

## The goal: Lenticulum in Sophia, faster than Julia's compiler

Daniel, 2026-12-26 (SR-161). "Faster than the Julia compiler" splits into two claims, and Sophia's chances differ:

- **Time to first result, and time after an edit.** Here the design has an advantage: compiled code keyed by content id survives the session, and an edit invalidates only what depends on it. Lenticulum has measured the opponent (Julia 1.13.4, fresh process, one run each): a first pass takes 13.5 s, 29.5 s with Zygote; with a precompile workload 1.1 s and 21.7 s, for about 60 s of precompiling. After the first pass, a graph of another structure takes 0.4 s.
- **Speed of the compiled code.** Both go through LLVM. The aim is parity on kernels (M5 asks for 1.2× of C). A lasting win needs something Julia's compiler lacks, such as facts proved about aliasing or bounds.

So the scoreboard comes first (B-117), then the ladder to Lenticulum (B-118): `LenticulumCore` has 4 320 lines and few dependencies (Adapt, LinearAlgebra, LuxCore, Random). Its `small_cholesky.jl` and `row_qr.jl` are self-contained numerics and a natural first rung.

Lowering Julia code is L4 of [[Languages]] and stays limited to a fragment ([[Julia SophiaLang Interoperability]]). Rewriting parts of Lenticulum in sophialang avoids that and needs arrays, mutation and effects in the core, which v0 does not have.
