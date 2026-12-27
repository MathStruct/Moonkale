# Sophia

**This repository is an experiment: We currently do not know much about the topic at all, so we query  a lot in order to gain understanding. However it is already the main code parsing backend for [Moonkale](https://mathstruct.org/Moonkale). And considered as model compiler for [Lenticulum](https://mathstruct.org/Lenticulum.jl). Whether we can hit all specifications the sophialang sub project has is to be discovered.**

Regardless of that if you have any feed back w.r.t. such an undertaking send us a message.

Please don't train any AI on any of this.

**Under development.** The store, its query language, the interface to Moonkale and building a store from `.sph` files run, with tests; sophialang has no interpreter or compiler yet. See `vault/Sophia Status.md` and `vault/Plans/Milestones.md`.

**Sophia** is a content-addressed store for code in any language: definitions keyed by the hash of their normalised structure, names as movable labels, proofs and test results as annotations and derived facts. **sophialang** is the store's own language: Julia-flavoured, multiple dispatch, dependent types as an exchangeable checker, and a principle of *autoresolve → unsafe → safe*. Its first job is to be the code store that the graph editor [Moonkale](https://github.com/MathStruct/Moonkale) edits.

Every declaration, expression, MLIR operation, LLVM instruction, test, doc comment and proof becomes a node keyed by a hash of its own normalised structure. Frontends elaborate source languages into one common core calculus; backends lower core terms through MLIR into LLVM IR. Code from different languages is meant to interoperate not through an FFI or a shared ABI, but by storing *equivalence edges* that carry machine-checkable evidence.

## Documentation

**Read it online:** Sophia's vault is published with Moonkale's on <https://mathstruct.org/Moonkale/>, under `sophia/`.

Every `.md` file here is an Obsidian note (the vault root is Moonkale's repository root), so `[[wikilinks]]` resolve across code and prose alike.

- **[vault/Start Here.md](vault/Start%20Here.md)** — how the vault is organised and its conventions; **[vault/Map of Content.md](vault/Map%20of%20Content.md)** — every note in reading order
- **[vault/The Original Idea.md](vault/The%20Original%20Idea.md)** — the original statement of the idea
- **[vault/Design/](vault/Design/)** — what it becomes once made precise: core calculus, hashing scheme, graph schema, equivalence ladder, roadmap, and an honest risk list. Start at `Design Overview.md`.
- **[vault/Background/](vault/Background/)** — background concept cards (LLVM, MLIR, Unison, hashing, rewriting, semantics, type theory, Julia internals)
- **[vault/State of the Art/](vault/State%20of%20the%20Art/)** — survey of prior art, and a table of what exists versus what does not
- **`Code Map.md`** in `vault/Design/` — index of the per-file design notes
- **The mathematics** — categorical semantics, logical relations, e-graphs, conjunctive queries, Datalog, incremental computation — is in the [CT-ML wiki](https://mathstruct.org/CategoryTheory-ML-Wiki/) (Track F), which every design note links to.

Formulas are Typst (`wypst`), diagrams are TikZ (`inline-tikz`).

## Layout

Sophia's crates are members of Moonkale's Cargo workspace, whose `Cargo.toml` is at the repository root.

```
crates/
  sophia-hash/      identity: canonical framing, BLAKE3 digests, recursive groups
  sophialang-core/  sophialang's core calculus and normaliser
  sophia-store/     the store, with SQLite, redb, LMDB and DuckDB backends and a conformance suite
  sophialang-syntax/ rendering profiles: printer and parser (Julia- and Rust-flavoured)
  sophialang-check/ the simple type checker: typed, wrong or not decided
  sophialang-eval/  the interpreter of core terms; runs `test` definitions
  sophia-interface/ what Moonkale wraps: nodes, edges, text, edits, profiles, the `query` dialect
  sophia-query/     Sophia's own query language: Datalog IR, Julia-flavoured syntax, content ids, executors
  sophia-ingest/    real code into Sophia: Metamath, and Julia, Rust and Python through Moonkale's normaliser
  sophia-bench/     the benchmark suite (criterion + a report binary)
  sophia-build/     `sophia build`: a store from a folder of `.sph` files
  sophia-cli/       the `sophia` command
  sophia-mcp/       the MCP server for agents over the query API
lang/               sophialang's own source: the sample and `std`, as `.sph` files
attic/              comment-only crates from the first design, kept as ideas
vault/              the vault: requirements, specifications, decisions, research, plans
experiments/        standalone measurement scripts
meta/               working material and agent scratchpads
Sophia.md           the landing page
```

Every `.rs` file has a `.md` sibling of the same name explaining it. The index is `vault/Design/Code Map.md`.

**Tools** come from `flake.nix` (from the repository root, `nix develop ./sophia`):
- `nix develop` gives Rust, sqlite3, zstd, metamath, Julia 1.13 (`julia`) and 1.12 (`julia112`);
- `nix develop .#lean` adds elan;
- `nix develop .#wasm` adds what CI's wasm job uses: `wasm-bindgen-test-runner` at Cargo.lock's wasm-bindgen version, Node 22 and clang, with the cargo runner set;
- every shell has Graphicle (`graphicle`, `graphicle-graph`) from its prebuilt release, unless the system already has a `graphicle`; also `nix run .#graphicle`;
- `sophia-corpora` clones set.mm into `$SOPHIA_CORPORA` (default `~/.cache/sophia-corpora`);
- `sophia-mathlib` fetches Mathlib with its build cache and builds lean4export (several GB).

```sh
cargo test --workspace                       # identity properties, store conformance and interface acceptance on both backends, syntax round trips
cargo run -p sophia-cli -- sample            # load the sample program into .sophia/store.sqlite
cargo run -p sophia-cli -- ls sample
cargo run -p sophia-cli -- text sample.add      # Julia-flavoured by default
cargo run -p sophia-cli -- profile rust         # the same code, Rust-flavoured
cargo run -p sophia-cli -- sql "SELECT kind, count(*) FROM definitions GROUP BY kind"
cargo run -p sophia-cli -- query 'select k, count(d) where def(d, k)'   # Sophia's own query language, any backend
cargo run --release -p sophia-bench --bin sophia-bench-report -- --sizes 1000,10000,100000
cargo run --release -p sophia-bench --bin sophia-mm-check -- --exe "$(command -v metamath)" "$SOPHIA_CORPORA/set.mm/set.mm" --sample 300
```

## Languages

Support for a language is stated by level, per feature, never as a share of definitions that get
an id. The levels are L1 parsed, L2 normalised (a canonical form and content id), L3 resolved
(names mean what the language means), L4 lowered (into a shared IR), L5 executable and L6 verified
([vault/Languages/Languages.md](vault/Languages/Languages.md)). `sophia ingest-code LANG PKG DIR`
reads Julia, Rust and Python through Moonkale's `moonkale-content-id` (pinned in
`crates/sophia-ingest/Cargo.toml`), so a definition has the same id in both tools.

| | L1 parsed | L2 normalised | L3 resolved | L4 to L6 |
| --- | --- | --- | --- | --- |
| **Julia** | yes (tree-sitter) | yes, Moonkale's ids; macros are hashed as written, not expanded | module-level names across `include`d files, and the generic function a method belongs to; `using` and re-exports are not followed, dispatch is not attempted | no |
| **Rust** | yes (tree-sitter) | partly: a definition using `for`, `match`, a closure, `while let` or `let`-`else` is refused and gets no id | names within one file, by spelling | no |
| **Python** | yes (tree-sitter) | yes, Moonkale's ids; methods inside classes are definitions | names within one file, by spelling | no |

The evidence: `crates/sophia-ingest/tests/code.rs` and `tests/module.rs` reproduce Moonkale's
golden ids and references for all three languages (L2, and L3 as Moonkale resolves);
`refusals_name_the_refused_rust_construct` pins the Rust refusals; Julia's generic-function
ownership is checked against Julia's own method table by `examples/julia_conformance.rs`, where
every disagreement on LinearAlgebra is a re-exported binding (`Base.Array` is `Core.Array`).
Metamath is ingested on its own path and its dependency analysis is checked against metamath.exe
(`sophia-mm-check`). The full matrix, with sophialang, the query language, Metamath and Lean, is in
the Languages note.

## Website

The repository's `site/build.sh` builds one site from Moonkale's vault (`markdown/`) and this folder, with [icosahedrite](https://github.com/MathStruct/Icosahedrite), the engine all MathStruct sites share.

- Math: formulas are written in Typst (Wypst syntax), and anything Typst rejects falls through to KaTeX.
- Diagrams are ` ```tikz ` fences in the Inline TikZ format.

```bash
site/build.sh --serve           # from the repository root; needs git and Node 22.18+
```

## Milestones in brief

| | Milestone | State |
| --- | --- | --- |
| M0 | identity: hashing, components, sophialang's core and normaliser | done |
| M1 | the store: SQLite and redb backends, names, lineages, method tables, facts, CLI, benchmarks | done (DuckDB and LMDB move to M2) |
| M2 | **the Moonkale interface**: rendering profiles in the database, the Julia-flavoured printer and parser, `sophia-interface`; four backends compared | done |
| M3a | **Sophia's own query language** (stratified Datalog, Julia-flavoured syntax, content ids, all four backends, magic sets, SQL translation, the `query` dialect for Moonkale) | done, first form |
| M3b | tools: an MCP server for agents over the query API | partly: the server is built (B-062 to B-064); B-018 is open |
| M4 | running code: interpreter, dispatch facts, cached test results | |
| M5 | compiling: LLVM, minimal binaries | |
| M6 | self-hosting starts | |
| M7 | other languages, abstraction mining, GC and concurrency runtimes | |

Full version: `vault/Plans/Milestones.md`. The earlier roadmap (Metamath, Lisp, cross-language equivalence first) is superseded; see `vault/Reading of the Earlier Vault.md`.

## Databases under evaluation

Four backends sit behind one trait and pass the same conformance suite: SQLite (default), redb, LMDB and DuckDB (`--features lmdb,duckdb`). Measured on synthetic code, LMDB is the fastest, SQLite the smallest and queryable, and DuckDB only suits analytics (`vault/Research/Database Comparison.md`, `vault/Plans/Benchmark Results.md`). LadybugDB, HelixDB, TypeDB, FalkorDB and TursoDB remain candidates.

## On disagreeing with any of this

The store is content-addressed, so it is not trusted: any node can be re-verified by rehashing it. And migration is re-elaboration from core terms rather than a text rewrite. So if you dislike the schema, write a different normaliser (a new hash version) and migrate (SPEC-001 §4.5) — that is a supported operation, not a fork.

## Prior art

The closest existing system is [Unison](https://www.unison-lang.org/), which content-addresses code by the hash of its syntax tree. Sophia borrows that and adds persisted IR layers, a multi-language frontend story, and equivalence edges carrying evidence. What is genuinely new — and genuinely risky — is the last of those; see `vault/Design/Open Problems and Risks.md`.

## License and contributing

MIT ([LICENSE](LICENSE)). MIT permits any reuse, including in proprietary software: derived work does not have to stay open source. How to contribute: [CONTRIBUTING.md](CONTRIBUTING.md); instructions for AI agents: [AGENTS.md](AGENTS.md).
