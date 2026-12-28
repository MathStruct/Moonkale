---
title: "Status"
description: What Moonkale can do today, area by area — built, partly built, designed only — checked against the code on 2026-12-26, with the open problems that matter most. The one place where status is kept.
tags: [status, moc]
---
**This page is the single place for "where are we".** The landing page, [[Home]], the README and the [[Roadmap]] link here instead of repeating it. Checked against the code on **2026-12-26**. It says what is there now; when and how each piece was verified is in the done notes of [[Backlog]] and on the feature's page.

## Next session

*Written by the orchestrator (see [[Backlog]]).* **2026-12-26.** New today: a model runs from the flow editor (*Run*, WP-10); recorded runs stand on their flow and two are compared (WP-38); `sophia build` makes a store from `.sph` files ([[SPEC-012 Sophialang Source Files]]); most findings of [[Review 2026-12-04 Gemini Carbon (external)]] are fixed. Sophia's content ids changed (`sophialang-core@1`, content-id normaliser 9) and there is no migration (Daniel, [[SPEC-006 Worlds, Artifacts and Evidence]] §6): rebuild a sophialang store made before.

**2026-12-27.** Also new: sophialang's own source with a first `std` is in `sophia/lang/`, and `sophia test` runs its tests (B-121, B-125, B-127); comments inside a definition are kept (B-041); SQL queries honour a deadline (B-099); a plot of a run's values shares its step with the flow (WP-40). The Julia libraries (`moonkale-julia`) are in `julia/` now, so no tag is needed (Daniel, [[ADR-0039 moonkale-julia lives in this repository again]]).

**2026-12-27, evening.** sophialang grows from text to running programs:

- **Language:** `struct`, `generic` and `method` have a text (B-123 a, b); a position is written `@index(k)` and shown as each profile counts (B-042). Methods are chosen by the types of all arguments in the interpreter, in a world it is given (B-131, slice a). Dispatch is recorded and test results name the methods they read (slice b), and a method can ask for `Array(Float64)`, as each type chooses which arguments it keeps (slice c, Daniel, [[SP-016 Dispatch on type arguments that are erased]]). A save refuses ambiguous methods as `sophia build` does (B-123 c).
- **Checks:** `sophia build` refuses ill-formed definitions (B-129) and shows what the optional type checker finds, at its place in the file (B-130a, b, c). `sophia test` keeps results of tests whose content did not change (B-128).
- **Flow and graph:** values inside subsystems and messages on wires (WP-38); Sophia's annotations as layers of the graph (WP-19); wiring in the flow editor is computed once per change.
- **Index:** Rust names and imports follow the crate's module tree in the folder cache (WP-21, WP-85). Before this, a repository with two `#[cfg]` variants of one module, as this one has, could not be indexed into the cache.
- **Primitives:** 21 operations have a stated meaning, a Rust reference and a comparison with real Julia (B-113), and the interpreter runs them; `std.float` has `log` and `sqrt`.
- **Math in Markdown:** one parser finds formulas in every common delimiter form and chooses LaTeX or Typst for each (WP-36); the editors do not use it yet.
- **Design:** [[Abstract Types]] are open and a bound is written in the parameter list (Daniel).
- **Plan:** [[The Ladder to Lenticulum]] lists what keeps each method of `LenticulumCore` from being lowered, and a first target.

**2026-12-28.** The Lenticulum library is in: a factor graph drawn in the flow editor becomes a program for Lenticulum.jl, and its wires can have a direction (WP-09a, b; switch on *Lenticulum library* in a build with the `julia` feature). sophialang has a core for abstract types with bounds (B-115, step 1) and an accepted design for vectors ([[Array Values]]).

A tree can also add its own methods to `+` and other built-ins, and `std` does so for `Index` (B-123).

Later that day: vectors are values in sophialang, with `[a, b]`, `v[i]` and `length`. A factor graph built in Julia is written for the flow editor with `Moonkale.write_flow` (WP-09d). The rich Markdown editor keeps math in every delimiter form when it saves (P-249); forms it cannot render yet show as source.

In the evening:

- **Math:** the rich Markdown editor draws every formula with KaTeX or Typst, whichever it is (WP-36). Which one comes first is a setting, and *Normalise math* rewrites a note's delimiters.
- **Runs:** an RxInfer program shows its values after every iteration while it runs (WP-38; needs RxInfer 6). The Lenticulum library has been run from drawing to values with real Julia (WP-09c), and its runs show the messages on the wires and an energy per factor.
- **sophialang:** abstract types and bounds can be written (`abstract`, `<:`; B-115, step 2), and the type checker knows vectors. The first function of Lenticulum runs: `logdet` of a `SmallCholesky`, which holds a matrix: `Matrix(A)` is a value now, made with `reshape`. A `struct` or a `data` can have type parameters, `struct Dual(T<:Real) <: Real` (B-126).
- **Queries:** Datalog over any source's graph in the query panel (WP-20).

Test results kept by an older build are not reused; the tests run once more.

**What to work on** is the queue in [[Backlog]]. A session takes the task the orchestrator gives it.

**Known, still open:** P-247 (the Windows CI job hung while a folder watch started) has a time limit; its cause is suspected, not shown. The Review and Runs extensions have not been tried on a desktop or a phone.

Legend: ✅ built and tested · ◐ partly built (the missing part is named) · 📝 designed only, no code

## By area

### The workbench

| area | state | notes |
|---|---|---|
| **Workbench** (docking, rail, menus, palette, quick open, keybindings, phone shell) | ✅ | [[ADR-0010 dioxus-workbench for layout]]; Simple and Detailed densities, shortcuts shown in place ([[ADR-0027 Simple by default]]); keymap presets and mouse maps ([[Input Layouts]]); [[Languages and Themes\|English, German, Chinese and themes]] (German and Chinese await a native review) |
| **Sessions, recovery, crash safety** | ✅ | named sessions ([[ADR-0025 Sessions are the outermost state]]), unsaved-buffer recovery ([[ADR-0026 Memory and the store]]), safe mode and per-extension panic guards ([[Crash Safety]]) |
| **Overview and linked panels** | ✅ | tab cards across windows ([[editors/Overview\|Overview]]), link groups ([[Linked Panels]]); drag-to-dock and other follower kinds are later work |
| **Folders** (several, watched, file operations, trash, find and replace) | ✅ | content-checked saves; two narrow races are accepted limits ([[Security]]) |
| **Remote folders over SSH**, desktop as a server's client | ✅ | |
| **Projects** (saved sets of sources) | 📝 | [[Projects and Sources]] |

### Editors and views

| area | state | notes |
|---|---|---|
| **Code editor**, CodeMirror (LSP, highlighting, wiki-links, presence) | ✅ | full-text LSP sync |
| **Code editor**, Rust (opt-in) | ◐ | editing, LSP, search, folds, previews, accessibility; not the default: the frame-rate gate and Android acceptance are open ([[Rust Code Editor Roadmap]], [[Backlog Deferred]]) |
| **Markdown** (rich and source, wiki-links, math, front matter) and **Typst preview** | ✅ | |
| **Diagram fences** (Typst math, Mermaid, TikZ) | 📝 | [[Markdown Diagrams and Math]] |
| **Graph view** (wgpu 2D/3D, local mode, several folders, e-graph drawing) | ✅ | coarse tiers for large sources; cached cuts and nested navigation are open ([[Case Selector]], [[Graph View]]) |
| **Flow editor** | ◐ | editing, code generation, subsystems, plates and typed spaces ([[ADR-0032 Plates and typed spaces]]), components on the canvas; libraries are separate (Lux.jl behind `julia`). *Run* starts a generated model in a terminal after a second click; tried with real Julia for RxInfer and Lenticulum ([[Flow Editor]]) |
| **Live runs** | ◐ | a run in a Moonkale terminal shows its values on its flow, with a slider over steps; the opt-in *Runs* extension keeps records, shows one on its flow and compares two. RxInfer's and Lenticulum's programs send values while they run. Missing: programs that send messages on wires or energies on factors; Lux and ModelingToolkit send nothing. Tried in the web build only |
| **Table editor** and **Plot** | ✅ | sort, filter and keyset pages in the database, typed cells, SQL cell edits with undo ([[Table Editor]]); plots with database aggregation, saved specs, SVG export and live data ([[Plotting Requirements]]). No PDF/PNG export |
| **Image viewer** | ✅ | |
| **Terminal**, xterm and Rust | ✅ | traces become graphs; password prompts are not shared |
| **Notebook editor** | 📝 | [[Notebook Editor]] |
| **Reviews** (opt-in flashcards of the MathStruct sites) | ◐ | tried in the web build only; later: decks from a vault, program cards, sync without a file |

### People, agents and version control

| area | state | notes |
|---|---|---|
| **Agent** (sessions, saved agents, policy gate, MCP, server sessions, Claude Code) | ✅ | it can reveal, select and show results ([[Agents in the UI and on the Graph]]) |
| **Proposals** (an agent's text and SQL row changes, reviewed) | ◐ | missing: author and time on a proposal, a durable inbox |
| **Git** (changes, hunk staging, blame, branches, stash, sync, text conflicts) | ✅ | binary and mode conflicts need external Git ([[Version Control Requirements]]) |
| **History** (entity log, restore, compaction) | ✅ | |
| **Presence** (who is here, cursors, graph pointers, follow) | ✅ | opt-in sharing; keyboard sharing waits for accounts |
| **Shared editing** (CRDT) | 📝 | [[Collaboration]] |
| **Annotations** (in the UI) | 📝 | [[Annotations]]; Sophia stores can hold them |
| **Unicode input** | 📝 | [[Unicode Input]] |

### Code graph and search

| area | state | notes |
|---|---|---|
| **Index**: wiki-links; Rust, Julia and Python definitions | ✅ | one schema, ids that survive body edits ([[Code Graph Schema]]) |
| **Calls, references, imports** (Rust, Julia, Python) | ◐ | syntactic, within a file and through explicit folder imports; no compiler-backed dispatch ([[Indexing]]) |
| **Content ids** | ◐ | default-off, on request; a conservative syntax subset, not semantic equivalence |
| **Sophia folder cache** | ✅ | desktop, mobile and server: `.moonkale/code.sophia`, the default code graph, with a visible fallback to the in-memory index ([[ADR-0030 Where the truth lives]]) |
| **Folders whose truth is the store** | ◐ | detected and labelled, read-only for the code graph; nothing creates one yet |
| **Structural edits from the graph** (Rust) | ◐ | default-off: rename and moves within a file; moves to another file are missing ([[Rust Lossless Syntax and Patches]]) |
| **Index**: other languages | 📝 | [[Core Languages]] |
| **Search** (BM25 and embeddings) | ✅ | in memory, rebuilt on open |
| **Sophia and sophialang** (store, query language, MCP server, ingestion) | ◐ | developed in `sophia/`; no dispatch, interpreter or compiler yet ([[Sophia Status]]) |

### Extensions, server and publishing

| area | state | notes |
|---|---|---|
| **Extensions, static** (Rust crates, tiers, permissions, settings) | ✅ | the catalogue is compiled in ([[Extension Catalogue]]) |
| **Extensions, wasm** (JSON ABI, commands and tools) | ◐ | no UI contributions, no manifest file ([[ADR-0013 JSON ABI before components]]) |
| **Manifest, activation events, more contribution points** | 📝 | [[Contribution Points]], [[Manifest Reference]], [[Host API Reference]] |
| **Server** (`moonkale-server`: token, TLS, jail, audit, terminal switch) | ◐ | one token, no accounts |
| **Reader mode** (published sources) | 📝 | [[Publishing Sources]] |

## Sources

| source | state | notes |
|---|---|---|
| Folder | ✅ watched | all platforms; Android: private storage only |
| SQLite, DuckDB (and CSV/TSV/Parquet folders) | ✅ typed row writes | desktop, server; data-folder views are read-only |
| Turso | ✅ typed row writes | desktop, server |
| redb, RocksDB, HelixDB (embedded) | ◐ read-only | desktop, server |
| LadybugDB | ✅ read-only | Linux only (P-144) |
| Sophia stores (`*.sophia`) | ◐ | names, definitions, text edits, read-only `sql` and `query`; no annotation edits ([sources-sophia](https://github.com/MathStruct/Moonkale/blob/master/packages/sources/sophia/sources-sophia.md)) |
| Unison codebase | ✅ read-only, default-off | needs `ucm`; a snapshot, reopen for updates |
| Postgres/Supabase, Redis, TypeDB, FalkorDB, HelixDB over HTTP | 📝 | [[Data Sources]] |
| Git-host repositories, REST/GraphQL APIs, Julia depot | 📝 | [[Projects and Sources]] |

## Platforms

The latest release is `261118-proto` ([[Install]]).

| platform | state |
|---|---|
| Linux desktop, web, server | ✅ tested |
| Android | ✅ release APK, tried on a Galaxy S10e; no database drivers, PTY or wasm runtime on the phone |
| macOS | ◐ released; library tests run in CI; the UI is not checked here |
| Windows | ◐ released; library tests run in CI; [[Windows check]] is open |
| iOS | 📝 |

## Numbers

Counted on 2026-12-26: 64 workspace crates (10 of them Sophia) · about 155 000 lines of Rust under `packages/` without vendored code, 55 000 under `sophia/` · about 1 300 Rust test functions · 104 browser suites in `run-all.sh`, 38 of them in CI · Rust 1.95 or newer.

CI runs on `master`: formatting and layering rules, tests, clippy and the wasm check, the Sophia crates, dependency and vendored-file checks, short fuzzing and Windows/macOS library tests (both advisory), and the browser suites.

## Most important open problems

1. **Security.** #20 (three low server findings, waiting for accounts). No accounts, no CSP: don't expose a server beyond a trusted network ([[Security]], [[Audit 2026-09-23]]).
2. **Desktop, phone and Windows checks** need a person: the frame rate of the Rust editor, the [[Windows check]], Review and Runs outside the browser ([[Backlog Deferred]]).
3. **`Workspace` is one large facade** (R-37, [[Milestone 18 - Library Refactor]]).
4. **Nothing syncs internal state** between devices (R-36, [[Internal State]]).
5. **Installed desktop builds** have no log file or panic dialog (P-032, [[Debugging and Logging]]).

## Next

The queue in [[Backlog]] is the order of work; the [[Roadmap]] is the longer view.
