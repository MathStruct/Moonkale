#overview #implementation

> Sources: index of the per-file design notes

Every source file in the repository has a markdown sibling of the same name describing what it is for. Because the vault root is the repository root, those siblings are ordinary vault notes and link into the rest of the design. This note is the index of them.

The crates under `crates/` and the scripts under `experiments/` are implemented code; only `attic/` is comments only. See [[Sophia Roadmap]] for what comes next.

## Rust — `crates/` (implemented, 2026-10-20)

| Crate | File | Note | Role |
| --- | --- | --- | --- |
| `sophia-hash` | `sophia_hash.rs` | [[sophia_hash]] | identity: framing, digests, components; language-agnostic |
| | `canonical.rs` | [[canonical]] | the tag-length-value framing shared with Moonkale |
| | `component.rs` | [[component]] | SCCs and the canonical order of recursive groups |
| | `merkle.rs` | [[merkle]] | component, member and nominal digests; `Record` |
| | `digest.rs` | [[digest]] | the 256-bit digest type |
| `sophialang-core` | `sophialang_core.rs` | [[sophialang_core]] | sophialang's core calculus and normaliser, and the mandatory checks ([[well_formed]]) |
| | `debug.rs` | [[debug]] | `Debug` in derive's layout without recursion (SP-015) |
| | `term.rs` | [[term]] | core terms |
| | `definition.rs` | [[definition]] | definition kinds and bodies |
| | `encode.rs` | [[encode]] | canonical encoding, decoding, display data |
| | `normalise.rs` | [[normalise]] | batches of drafts → records |
| | `src/prims.rs`, `tests/prims.rs`, `tests/julia-semantics/prim_oracle.jl`, `tests/julia-semantics/prim_oracle.tsv` | [[prims]], [[prim_oracle]] | B-113: what each `Prim` operation means, compared with real Julia |
| | `builtin_methods.rs` | [[builtin_methods]] | which methods a built-in may have, and the type each belongs with (B-123) |
| | `samples.rs` | [[samples]] | the 16-definition sample program |
| | `named.rs` | [[named]] | nominal ids from full names, for stores built from files |
| | `tests/identity.rs` | [[sophialang_core]] | identity properties of the normaliser |
| `sophia-store` | `sophia_store.rs` | [[sophia_store]] | the store over interchangeable backends |
| `sophia-store` | `folder.rs` | [[folder]] | folder stores (SPEC-009): `replace_files`, file manifests, the derived mode, `text_source` |
| | `source_build.rs` | [[source_build]] | stores built from `.sph` files: `replace_sources` |
| `sophia-store` | `tests/folder.rs` | [[folder]] | `replace_files` on four backends |
| `sophia-store` | `examples/folder_garbage.rs` | [[folder_garbage]] | how much of a folder store no current file reaches (before garbage collection) |
| | `backend.rs` | [[backend]] | the backend traits |
| | `logic.rs` | [[logic]] | the store's rules |
| | `batch.rs` | [[batch]] | several changes in one write transaction |
| | `comment_sets.rs` | [[comment_sets]] | the comments of a definition, as annotations (B-041) |
| | `dispatch.rs` | [[dispatch]] | multiple dispatch: resolutions as facts of a world, by the rule of [[sophia/crates/sophialang-core/src/methods\|methods]], and which a change of a method table makes stale (B-039) |
| | `types.rs` | [[types]] | names, log, nominal entities, lineages, annotations, facts |
| | `codec.rs`, `query.rs`, `error.rs` | [[codec]], [[query]], [[error]] | value encoding, query results, errors |
| | `sqlite.rs` | [[sqlite]] | SQLite backend with the read-only guard |
| | `redb_store.rs`, `lmdb_store.rs`, `kv.rs` | [[redb_store]], [[lmdb_store]], [[kv]] | key-value backends and their shared logic |
| | `duckdb_store.rs` | [[duckdb_store]] | DuckDB backend (analytics) |
| | `tests/conformance.rs`, `tests/symmetric.rs` | [[sophia_store]] | the same tests on every backend; symmetric recursive components |
| `sophialang-syntax` | `sophialang_syntax.rs` | [[sophialang_syntax]] | profiles, printer, parser; the round-trip guarantee |
| | `lexer.rs`, `parser.rs`, `ast.rs` | [[lexer]], [[parser]], [[ast]] | text → surface tree |
| | `elab.rs`, `resolve.rs` | [[elab]], [[resolve]] | surface tree → core; shared name resolution |
| | `places.rs` | [[places]] | the source range of every node of an item's terms, for faults (B-130b) |
| | `tree.rs` | [[tree]] | `.sph` files: the `namespace` line, a whole tree elaborated together |
| | `read_back.rs` | [[read_back]] | reads a printed text back and compares ids (B-110) |
| | `print.rs`, `profile.rs`, `diagnostic.rs` | [[print]], [[profile]], [[diagnostic]] | core → text; profiles; diagnostics |
| | `comments.rs` | [[comments]] | comments anchored to places in a definition, and put back into a printed text (B-041) |
| | `tests/deep.rs` | [[parser]] | every pass at depth 100 000 on a 256 KiB stack |
| | `tests/bool_cases.rs` | [[Branching on Bool]] | `match` on the built-in `Bool`: fixed case numbers |
| | `tests/index.rs` | [[resolve]] | `@index`: counted per profile, round trips, its diagnostics (B-042) |
| | `tests/round_trip.rs`, `tests/review_gemini.rs` | [[sophialang_syntax]] | the round-trip guarantee; regression probes of the Gemini review |
| `sophialang-eval` | `sophialang_eval.rs`, `code.rs`, `machine.rs`, `ops.rs`, `dispatch.rs`, `types.rs` | [[sophialang_eval]] | the interpreter: closed core terms, generic functions in a given world, and `test`s, bounded, any depth |
| `sophialang-check` | `sophialang_check.rs`, `check.rs`, `types.rs`, `code.rs` | [[sophialang_check]] | the simple type checker: typed, wrong or not decided; optional |
| `sophia-interface` | `sophia_interface.rs` | [[sophia_interface]] | what Moonkale's adapter wraps (SPEC-004) |
| | `edit.rs`, `profiles.rs` | [[edit]], [[profiles]] | edits through text; profiles in the database |
| | `generic_text.rs` | [[generic_text]] | what a text's methods change in their generic functions (B-123) |
| | `tests/operators.rs` | [[generic_text]] | methods of built-ins through texts, exports and proposals (B-123) |
| | `tests/generic.rs` | [[generic_text]] | `generic` and `method` through the interface |
| | `propose.rs` | [[propose]] | an outside edit of an exported sophialang file as a proposal (SPEC-010 §5) |
| | `text_comments.rs` | [[text_comments]] | comments between a text and the store |
| | `tests/propose_text.rs` | [[propose]] | `propose_text` against the specification, compared with real edits (Mistral's review probes) |
| | `tests/acceptance.rs` | [[sophia_interface]] | SPEC-004 §9 on Sophia's side, both backends |
| `sophia-datalog` | `sophia_datalog.rs`, `schema.rs` | [[sophia_datalog]], [[schema]] | the Datalog engine without a store: the caller gives the base relations (ADR-0038) |
| | `ir.rs`, `syntax.rs`, `check.rs` | [[sophia/crates/sophia-datalog/src/ir\|ir]], [[sophia/crates/sophia-datalog/src/syntax\|syntax]], [[sophia/crates/sophia-datalog/src/check\|check]] | the IR; Julia-flavoured syntax and printers; sorts, safety, strata |
| | `plan.rs`, `magic.rs`, `eval.rs` | [[sophia/crates/sophia-datalog/src/plan\|plan]], [[sophia/crates/sophia-datalog/src/magic\|magic]], [[sophia/crates/sophia-datalog/src/eval\|eval]] | literal ordering; the magic-set rewrite; the native executor |
| | `test_schema.rs` | [[test_schema]] | a small schema for unit tests |
| `sophia-query` | `sophia_query.rs` | [[sophia_query]] | Sophia's own query language (SPEC-007): prepare, run, SQL, cache, store |
| `sophia-query` | `bounded.rs` | [[bounded]] | a hard memory bound for untrusted queries: a worker process under `RLIMIT_DATA` (B-017) |
| `sophia-query` | `bin/sophia-query-worker.rs` | [[sophia-query-worker]] | the worker binary of `bounded` |
| | `base.rs`, `facts.rs`, `canon.rs`, `sql.rs` | [[base]], [[facts]], [[canon]], [[sql]] | the store's base relations and reading them; canonical form and ids; the SQL translation |
| | `tests/set_oriented.rs` | [[sophia/crates/sophia-datalog/src/eval\|eval]] | the prefix path and anti-joins against tuple at a time (every backend) and SQL (B-014) |
| | `tests/review_gemini_bounded.rs` | [[bounded]] | what the caller keeps of a worker's pipes, and which aborts are the memory bound (issue 40) |
| | `sophia-mcp`, `sophia-cli`, `sophia-bench`: `tests/review_gemini.rs` | [[sophia_mcp]], [[main]], [[sophia_bench]] | the findings of issues 40 and 41, through the built programs |
| | `tests/review_mistral_b016.rs` | [[sophia_query]] | every op invalidates the cached results that read what it changes, and only those (SP-010 step 1, B-016; Mistral's review probes) |
| | `tests/execution.rs`, `tests/identity.rs`, `tests/properties.rs`, `tests/bounded.rs`, `tests/review_gemini.rs` | [[sophia_query]] | execution on every backend; syntax and identity; property tests; the memory bound; regression probes |
| `sophia-mcp` | `sophia_mcp.rs` | [[sophia_mcp]] | the agent server: MCP tools on stdio, built on `rmcp`, in permission classes behind startup flags; queries through `bounded` (B-062, B-063) |
| `sophia-mcp` | `backends.rs` | [[backends]] | the store on any of the four backends behind one `Backend` enum; which backends serve writes (B-064) |
| `sophia-mcp` | `bin/sophia-mcp.rs` | [[sophia-mcp]] | the `sophia-mcp` command |
| `sophia-mcp` | `bin/sophia-mcp-worker.rs` | [[sophia-mcp-worker]] | the server's copy of the query worker |
| `sophia-mcp` | `tests/stdio.rs`, `tests/backends.rs`, `tests/review_mistral.rs` | [[sophia_mcp]] | the real binary over stdio; every backend; the permission classes |
| `sophia-ingest` | `sophia_ingest.rs`, `metamath.rs`, `code.rs`, `module.rs` | [[sophia_ingest]], [[metamath]], [[code]], [[module]] | frontends for real code (B-16): Metamath into statements, proofs and library collections; Julia, Rust and Python through Moonkale's shared WP-66 normal form; generic functions keyed by (module, name) |
| | `source.rs` | [[source]] | source files as records and the ingest manifest; `reconstruct` rebuilds and compares every record |
| | `tests/bindings.rs` | [[code]] | Julia names equal Moonkale's golden `bindings.tsv` (SPEC-009 §8) |
| | `tests/code.rs`, `tests/metamath.rs`, `tests/module.rs`, `tests/generics.rs`, `tests/reconstruct.rs`, `tests/review_gemini.rs` | [[code]], [[metamath]], [[module]], [[sophia_ingest]] | golden ids and references per language; the Metamath frontend; generic functions as (module, name); records rebuilt from the store; regression probes |
| | `examples/generic_calls.rs`, `examples/mm_overlap.rs`, `examples/refusals.rs`, `examples/sexp.rs` | [[generic_calls]], [[mm_overlap]], [[refusals]], [[sexp]] | which generic-call spans are local names; overlap of set.mm and iset.mm; refused definitions by reason; tree-sitter S-expressions |
| | `examples/lean_export_stats.rs` | [[lean_export_stats]] | measures a lean4export file (statements, programs, proofs) |
| | `examples/lean_statements.rs` | [[lean_statements]] | E-10: repeated Lean statements by level of equality and cause; statement vs proof dependencies; axioms behind theorems |
| | `examples/lean_layout.rs` | [[lean_layout]] | M-1, M-2: lean copies of a SQLite store, verified by rebuilding from their sources; rebuild costs per file and definition |
| | `examples/fact_cache.rs` | [[fact_cache]] | B-035: fact cache hit rates over git histories and fresh checkouts; cache store size and lookup time |
| | `examples/lean_elab_costs.rs` | [[lean_elab_costs]] | B-035 part 2: Lean elaboration cost per command and declaration on a Mathlib sample, through [[elab_costs]] |
| | `examples/gemm_structure.rs`, `examples/gemm_structure.tsv` (role labels) | [[gemm_structure]] | E-2: name-free loop predicates on Rust and Julia gemm code, on the source and in the store, against role labels ([[Cross-Language Gemm Structure]]) |
| | `examples/julia_lowering.rs`, `examples/julia_lowering.tsv` | [[julia_lowering]] | B-118: what keeps each method of a Julia package from being lowered to sophialang core ([[The Ladder to Lenticulum]]) |
| | `examples/julia_conformance.rs`, `tests/julia-semantics/methods.jl` | [[julia_conformance]], [[sophia/crates/sophia-ingest/tests/julia-semantics/methods\|methods]] | Sophia's generic-function grouping against Julia's own method table ([[Julia Conformance]]) |
| | `src/conformance.rs`, `examples/julia_dispatch.rs`, `tests/dispatch.rs`, `tests/julia-semantics/calls.jl`, `tests/julia-semantics/dispatch/` | [[conformance]], [[julia_dispatch]], [[calls]] | part 3 of the conformance suite: what Sophia says a name in a body refers to, against Julia's lowered code ([[Julia Conformance]]) |
| | `tests/world.rs`, `tests/julia-semantics/world/` (`world_ledger` in `src/conformance.rs`) | [[conformance]], [[calls]] | part 4: what a method or an import added after loading does to Sophia's facts |
| | `tests/macros.rs`, `tests/julia-semantics/macros.jl`, `tests/julia-semantics/macros/`, `examples/julia_macros.rs` (`macro_ledger` in `src/conformance.rs`) | [[conformance]], [[macros]], [[julia_macros]] | part 5: what a module-level macro call makes in Julia against Sophia's definitions, and whether the id sees the macro |
| | `tests/closures.rs`, `tests/julia-semantics/closures.jl`, `tests/julia-semantics/closures/`, `examples/julia_closures.rs` (`closure_ledger` in `src/conformance.rs`) | [[conformance]], [[closures]], [[julia_closures]] | part 6: how Sophia's encoding binds each name in a closure (captured, the closure's own, a module name) against Julia's closure; keyword names the encoding loses |
| | `tests/globals.rs`, `tests/julia-semantics/globals.jl`, `tests/julia-semantics/globals/`, `examples/julia_globals.rs` (`global_ledger` in `src/conformance.rs`) | [[conformance]], [[globals]], [[julia_globals]] | part 7: whether Sophia treats each global binding that holds data as content (a `const`) or state (a mutable global), against Julia's binding partition; locals spelled like a binding |
| | `tests/parse.rs` (+ `parse.md`), `tests/julia-semantics/parse.jl` (+ `parse.md`), `tests/julia-semantics/parse/Project.toml`, `parse/src/Pars.jl`, `parse/src/More.jl` (+ their notes), `parse/truth.tsv`, `examples/julia_parse.rs` (+ `julia_parse.md`); `parse_ledger` in `src/conformance.rs` | [[conformance]], [[parse]], [[julia_parse]] | part 8: per-definition JuliaSyntax/tree-sitter parser agreement, refusals, silent differences and recovery diagnostics |
| | `tests/includes.rs` (+ `includes.md`), `tests/julia-semantics/includes.jl` (+ `includes.md`), `tests/julia-semantics/includes/Project.toml`, `includes/src/Inc.jl` (+ `Inc.md`) and the files it includes, `includes/truth.tsv`, `examples/julia_includes.rs` (+ `julia_includes.md`); `include_ledger` in `src/conformance.rs` | [[conformance]], [[includes]], [[julia_includes]] | part 9: include order, files and methods placed by Sophia's include graph against Julia's `include_callbacks` |
| | `src/expansion.rs`, `tests/expansions.rs`, `tests/julia-semantics/expansions.jl`, `tests/julia-semantics/expansions/` (`src/Exp.jl` + `Exp.md`, `truth.tsv`, `macros.tsv`), `examples/julia_expansions.rs` | [[expansion]], [[expansions]], [[julia_expansions]] | E-4: Julia's expansions of module-level macro calls, spliced in and ingested; methods recovered, transformation records with input addresses ([[Semantic Boundary Experiments]] §E-4) |
| | `src/derivative.rs`, `tests/derivatives.rs`, `tests/julia-semantics/derivatives.jl`, `tests/julia-semantics/rules/` (`Project.toml`, `Manifest.toml`, `Rules.md`, `variants/*/`, `truth.tsv`), `examples/julia_derivatives.rs` | [[derivative]], [[derivatives]], [[Rules]], [[julia_derivatives]] | E-5: three keys for Zygote's derived programs, computed without running it, scored against what Zygote builds |
| | `src/layers.rs`, `tests/layers.rs`, `tests/julia-semantics/layer_programs.jl`, `tests/julia-semantics/layers/` (`Project.toml`, `Manifest.toml`, `truth.tsv`, `reverse.tsv`), `examples/julia_layers.rs` | [[layers]], [[layer_programs]], [[julia_layers]] | E-6: one derivative at two layers (Zygote at Julia IR, Enzyme at LLVM IR) stored as records with a fact and a `tested` equivalence annotation; Enzyme's module text with addresses and session numbers normalised |
| | `src/invalidation.rs` (+ `invalidation.md`), `tests/invalidation.rs`, `tests/julia-semantics/dispatch_facts.jl` (+ `dispatch_facts.md`), `tests/julia-semantics/invalidation/` (`Inval.jl`, `setup.jl`, `changes/`, `truth/`; `linalg/setup.jl` and `linalg/changes/` for LinearAlgebra), `examples/julia_invalidation.rs` (+ `julia_invalidation.md`) | [[invalidation]], [[dispatch_facts]], [[julia_invalidation]] | E-3: dispatch facts recorded from Julia; Sophia's stale set for an added method by signature overlap (and specificity) against what changed and Julia's invalidation log |
| | `src/trust.rs`, `tests/trust.rs` | [[trust]] | proof trust records (SPEC-006 §5, E-0): a checker's verdict per proof as annotations; the queries "rests only on checked proofs" and its complement |
| `sophia-interface` | `examples/edit_timing.rs` | [[edit_timing]] | B-15's steps on `Interface` directly, to separate Sophia's share |
| `sophia-interface` | `examples/listing_timing.rs` | [[listing_timing]] | `children` and `all` on a large store (Moonkale's Explorer calls) |
| `sophia-interface` | `tests/wasm_read.rs` | [[sophia_interface]] | the read path on wasm32 under Node, from a store's bytes (SPEC-009 §4) |
| `sophia-interface` | `tests/wasm_deep.rs` | [[sophia_interface]] | every pass at depth 100 000 in wasm (Node, Firefox) |
| `sophia-interface` | `tests/wasm_fixture.rs`, `tests/fixtures/web.sophia` | [[sophia_interface]] | the fixture store, and `from_bytes` natively |
| `experiments/b15-edit-loop` | `run.sh` | [[run]] | B-15: Moonkale's `edit_loop` on synthetic stores of 10³–10⁵ definitions |
| `sophia-bench` | `sophia_bench.rs`, `bin/sophia-bench-report.rs`, `bin/sophia-bench-mcp.rs` | [[sophia_bench]], [[sophia-bench-report]], [[sophia-bench-mcp]] | the benchmark suite |
| | `bin/sophia-mm-check.rs` | [[sophia-mm-check]] | Metamath dependency answers against metamath.exe |
| | `bin/sophia-mm-trust.rs` | [[sophia-mm-trust]] | E-0: checks set.mm with metamath.exe, records trust annotations, times the trusted-closure query |
| | `bin/sophia-bench-print.rs` | [[sophia-bench-print]] | B-110: what reading printed text back costs |
| | `benches/micro.rs` | [[sophia_bench]] | micro-benchmarks B-01, B-02, B-04 ([[Benchmark Plan]]) |
| `experiments/ad-materialization` | `ad_costs.jl` | [[ad_costs]] | E-AD-0: cost of producing vs running a derivative (Julia) |
| | `reactant_persist.jl` | [[reactant_persist]] | E-AD-1: split the first call; restore a compiled derivative in a fresh process |
| | `pkgimage_reuse.jl`, `pkgimage_control.jl`, `ADCache/` | [[pkgimage_reuse]], [[pkgimage_control]], [[ADCache]] | E-AD-1: the same through Julia's package image (fails) |
| `experiments/staged-compilation` | `lux_train_step.jl` | [[lux_train_step]] | E-7: a Lux training step compiled by Reactant: compile vs step time, sizes, reproducibility, restore |
| | `executable_objects.py` | [[executable_objects]] | E-7: compares XLA CPU executables after sorting their object files |
| `experiments/lean-recheck` | `recheck.sh` | [[recheck]] | E-10: re-checks every Mathlib module with Lean's kernel (`leanchecker`), per module |
| `experiments/lean-elab-costs` | `elab_costs.lean` | [[elab_costs]] | B-035 part 2: times each source command of one Lean file through Lean's frontend, synchronously |
| `sophia-cli` | `main.rs` | [[main]] | the `sophia` command |
| `sophia-build` | `sophia_build.rs`, `config.rs`, `check.rs`, `test_results.rs` | [[sophia_build]], [[config]], [[test_results]] | `sophia build` (SPEC-012): a folder of `.sph` files and `sophialang.toml` as a store |
| | `tests/lang.rs` | [[sophia_build]] | builds `sophia/lang/`, sophialang's own source |

The comment-only crates of the first vault (`sophia-core`, `sophia-equiv`, `sophia-emit`, `sophia-frontend-metamath`) are kept as ideas in `attic/`: [[sophia_core]], [[elaborate]], [[effects]], [[sophia_equiv]], [[egraph]], [[witness]], [[sophia_emit]], [[attic_metamath]].

## Julia

The comment-only Julia skeleton (`src/*.jl`, `Project.toml`) was deleted on 2026-10-20 (S-ADR-0004: Rust only). Julia may come back much later, for analytics on the code graph (SR-24).

## Reading order for someone new

1. [[Sophia Status]] and [[SPEC-001 Sophia Store v0]]: what the system is now
2. [[sophia_hash]] → [[canonical]] → [[component]] → [[merkle]]: how identity works, and what can go wrong with it
3. [[sophialang_core]] → [[term]] → [[encode]] → [[normalise]]: the first language
4. [[sophia_store]] → [[backend]] → [[logic]] → [[sqlite]] / [[redb_store]]: how it is stored, and the measurements ([[Benchmark Results]])

## Where the risk is concentrated

Three files, for three different reasons:

- [[canonical]] and [[encode]] — the only silent failure mode in the system. An over-coarse canonical form identifies two different programs and nothing downstream detects it.
- [[sophia_store]] — carries the empirical questions of [[Database Comparison]] and that could invalidate the architecture: whether querying IR back out is competitive with regenerating it ([[Open Problems and Risks]]).
- [[sophia_equiv]] — where a careless default turns the project into a miscompilation generator, via the congruence problem in [[Equivalence and Witnesses]].

## Related

- [[Repository Layout]] · [[Design Overview]] · [[Sophia Roadmap]]
- [[Tests and Documentation as Nodes]] — these paired files are a manual, filesystem-level version of the `DOCUMENTS` edge
