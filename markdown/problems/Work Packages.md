---
title: "Work Packages"
description: The open work cut into packages that several agents can carry at once without colliding — each with its files, dependencies, size and acceptance — plus the rules that keep parallel branches mergeable. Drafted 2026-10-14 for a multi-agent setup.
tags: [planning, agents, moc]
---
The [[Roadmap]] is the order and [[Status]] is where things stand. This page cuts the open work into **packages** that run in parallel. The aim is that several agents work at once with little waiting: on each other's branches, on the same hot file, or on a decision only Daniel can make. The direction behind the choice of packages is the [[North Star]].

## The queue

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2026-12-26.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `B-` rows are in [[Sophia Backlog]].

**Ready.** These touch different files, so they can run at the same time.

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | WP-38, part 5 | A recorded run shown on its flow, and two runs side by side (LT-13). Read [[Lenticulum Frontend Requirements]], [[ADR-0034 Run records]], [[ADR-0036 A run is found in a terminal]], [[ADR-0037 Runs are recorded by an extension]] | `editors/flow`, `extensions/runs`, `services/live` | M | — |
| 2 | B-097 with B-101 | sophialang prints and parses back without a changed id; `##` comments. Issues 27 to 31 and 52 | `sophialang-syntax` | M | — |
| 3 | B-105 with B-103 | The missing edges and the nominal-kind bugs of Moonkale's interface. Issues 35, 37 and 54 | `sophia-interface` | M | — |
| 4 | B-104 with B-106 | Checks over a whole component; the backends agree. Issues 26, 32, 33 and 34 | `sophia-hash`, `sophia-store` | M | — |
| 5 | B-107 | The query worker, the MCP server, the CLI and the benchmarks. Issues 40 and 41 | `sophia-query/src/bounded.rs`, `sophia-mcp`, `sophia-cli`, `sophia-bench` | M | — |
| 6 | WP-27 with WP-23 and B-109 | [[Status]] checked against the code; what is left of issues 15, 20 and 45, and close what is done | docs, `Cargo.toml` (`rust-version`) | S | — |

**Next, when what they wait for is merged:**

- after 1: WP-10 (run a model from the editor), then WP-09 (the Lenticulum library; split it first);
- after 2: B-041 (comments inside a definition), then B-042 (an `Index` type);
- after 3: B-060 with B-098 (a text save is one transaction);
- after 4: B-099 (`run_sql` honours the deadline), then B-108 (ingestion and experiment scripts, issues 42 and 44);
- then B-039 and B-038 (dispatch and the interpreter, milestone M4), WP-19 (annotations as layers).

**Deferred by Daniel's instruction of 2026-12-26.** Nobody starts these until he says so.

- *No project of the organization needs them:* more work on the HelixDB, Turso, RocksDB and LadybugDB backends; WP-12, WP-16 and WP-17 (Supabase, schema view, Postgres), WP-18's rest (Unison), lane H (WP-31 to 35), WP-41 (workflow runner), WP-42 (market data), WP-44 (JSON Canvas), WP-58 (egui), WP-62 (3D and headsets), WP-73 (herdr). Their security and dependency fixes are not deferred.
- *They need a person at a device:* WP-02's last gate ([[Desktop FPS check]]) and so WP-03's cutover, WP-24 (Android), WP-55 (benchmarks on a quiet machine), the [[Windows check]], trying the Review and Runs extensions on a desktop.
- *They need a package server the cloud sessions do not reach:* RxInfer's callbacks connected to `Moonkale.jl` (WP-38). Allowing `pkg.julialang.org` in the environment's network settings would unblock it.

## Rules for parallel work

1. **One task, one session, one branch, one pull request to `dev`** (`AGENTS.md`).
2. **Hot spots have one owner at a time.** These files and crates conflict whenever two branches touch them. A package that needs one claims it in the table below first, and releases it when merged:

   | Hot spot | Why it conflicts | Owner now |
   |---|---|---|
   | `moonkale-core` (`Value`, `Node`, `Query`) | every crate depends on it | — |
   | `ext-api/src/flow.rs` + `ext-api/CHANGELOG.md` | every library and the panel; each change is a tag | — |
   | `graph-render` + the committed wasm in `graph-assets` | binary output; two rebuilds can't merge | — |
   | `Cargo.toml` / `Cargo.lock` (workspace) | every dependency change | merge in order; rebase, don't hand-merge the lock |
   | `markdown/problems/Problem Log.md` | every agent logs | append-only, numbers reserved below |

3. **Numbers are reserved, not guessed.** ADR and P- numbers come from this table. The orchestrator gives them out and writes the name next to each; ask it before using one.

   | Series | Next free | Reserved |
   |---|---|---|
   | ADR | ADR-0038 | ADR-0037 Claude (runs are recorded by an extension, WP-38, accepted), ADR-0036 Claude (a run is found in a terminal, WP-38, accepted), ADR-0035 Claude (what a running model sends, WP-38, accepted), ADR-0034 Claude (run records, WP-38, accepted), ADR-0033 Claude (published cards are rebuilt before they are shown, WP-81, accepted), ADR-0032 Claude (plates and typed spaces in the flow model, proposed), ADR-0031 Claude (where annotations live: Sophia annotations in store-truth folders, the jsonl elsewhere, accepted), ADR-0030 Claude (where the truth lives: legacy folders keep files, everything else Sophia, accepted), ADR-0029 Claude (Sophia stores the code graph, accepted), ADR-0028 Claude (files or the graph, accepted: B), ADR-0023 codex (native editor frame measurements, merged), ADR-0024 Claude (block symbols, done), ADR-0025 Claude (sessions, accepted), ADR-0026 Claude (memory and the store, accepted), ADR-0027 Claude (simple by default, accepted) |
   | P- | P-249 | P-248 Claude (the first click after a new panel closed the wrong one); P-247 Claude (a watcher test hung on Windows); P-246 Claude (plates and typed spaces review findings, WP-37); P-245 Claude (factor subsystem review findings, WP-08); P-244 Claude (live plot review findings: load race, data epochs for stores, WP-40); P-243 Claude (plot step 2 review findings: spec source through a link, SQL aggregate fixes, WP-40); P-242 codex (sharing announcement test outruns remote position at 6× CPU); P-241 codex (standalone fuzz target directory collides with native graph artifacts, procedure corrected); P-240 codex (flow codegen swallowed per-operation write refusals, WP-49 audit); P-239 codex (empty staged diff tab and status refresh race, NEXT-41); P-238 codex (Sophia patches need the fetched rendering, SR-150); P-237 codex (literal pathspecs break stash cleanup, WP-52); P-236 codex (overview dirty-close confirmation focus, WP-26/60); P-235 codex (focus restoration needs the retained panel, WP-64); P-234 codex (guarded futures overflow the wasm stack, WP-57); P-233 Claude (structural edits need index nodes in the Sophia graph); P-232 codex (Sophia All(1000) namespace scan profile, upstream request); P-231 codex (Sophia replay generic memberships, resolved upstream in v0.1.1); P-230 Claude (macOS watch tests see the fixture's own writes); P-229 codex (Sophia full graph traversal worker stack exhaustion; coarse metadata path fixed, upstream traversal open); P-228 codex (pulse browser measurement wrap aliasing, resolved); P-227 codex (flow codegen overwrite content version, resolved); P-225 codex (native FPS recorder idle/input accounting), P-226 codex (real-desktop undo: keyboard layout, resolved); P-222–P-224 Claude (desktop graph blank on WebKitGTK 2.54; panning far out moves nodes; 100k first render 15 s); P-221 Claude (release web client vs Rust 1.99 strip); P-220 Claude (flaky graph-rename diagnostic wait); P-217–P-219 Claude (Windows findings: tab after minimise, Rich relative images, CodeMirror find bar); P-216 Claude (graph surface over the texture limit); P-215 Claude (overlays outside the workbench variables); P-214 Claude (Windows window placement in the work area); P-213 Claude (Windows source builds need LLVM for RocksDB's bindgen); P-212 Claude and codex (pulldown-cmark offset panic); P-211 codex (preview row queries and folding repeated full text work, WP-69); P-210 codex (complete multi-document rename and coordinated history); P-209 codex (bounded CI startup recovery and diagnostics); P-208 codex (graph rename refuses multi-file subsets); P-207 codex (CodeMirror external UTF-16 boundaries); P-206 codex (save completion must acknowledge submitted text); P-205 codex (graph structural preview freshness); P-204 codex (revision-aware structural proposals); P-203 codex (nested browser fixture workspace); P-202 codex (WP-67 lossless patch foundation); P-200 codex (WP-66 experimental v1 committed c564f15c); P-201 Claude (workspace-settings writes overlapped); P-199 codex (Ladybug prebuilt metadata in a read-only registry, NEXT-5); P-198 codex (Rust editor accessibility/backend activation, committed 80d4cb96); P-186–P-194, P-196 (editor frames) and P-197 (documentation previews) are codex's, merged 2026-10-15; P-195 is whole-drive watching (Claude) |

4. **Done means mergeable:**
   - the gates (fmt, layering, colours, strings, tests, clippy, docs, wasm check);
   - the package's own browser suites, plus the suites of every crate it touched;
   - the docs it changes (the feature's page, [[Status]], [[Extension Catalogue]] when an extension changes);
   - a pull request that says what was verified, what was skipped and what is open.

   The orchestrator merges it. No review by a second agent is needed for now.
5. **No idle waiting.** A blocked task says in its pull request what blocks it, and the session finishes the rest of it.
6. **Merge often, small.** A package that runs longer than about three sessions is split. `dev` moves daily, and each branch merges it before its pull request is opened.

## The packages

Size: **S** is about one agent session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot.

### Lane A: the code editor

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 01 | **60 FPS benchmark and baseline** (CED-R22): `editor-fps.mjs` measures frame intervals while typing, holding arrows, scrolling and dragging a selection, in an ordinary file and the 3 MB one | `packages/web/tests/e2e`, docs | — | S | p50/p95/max per interaction recorded in the roadmap |
| 02 | **60 FPS fixes**, profile-led | `code-view`, `editors/code-native` | 01 | M | p95 ≤ 16.7 ms, no frame > 50 ms, on web and desktop release builds |
| 03 | **Rust editor to default** (M3–M5 of the [[Rust Code Editor Roadmap]]): LSP parity, Moonkale context, cutover | `code-view`, `editors/code*`, `services/lsp*` | 02 | L (split per milestone) | each milestone's gate in the roadmap |

### Lane B: the graph engine and canvas

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 06 | **Coarse tier**: 1M nodes ([[Case Selector]]) — 2026-10-23: bounded hierarchy queries, source-size selector and one-region aggregate navigation implemented; hermetic production-panel fixture and native million-node projection; Sophia copy: 3.68 s cold / 1.81 s warm for 199,257 nodes → 2; cached cuts/layouts and upstream full traversal remain open | `graph-render` ★ | — (04 merged) | L | a 1M-node fixture stays interactive |

WP-04/05 contribution completed by codex (2026-10-23), commits to be made by
Claude because this worktree's git metadata is read-only. Commit list (exact
paths in the untracked root `COMMITS-from-codex.md`):

1. WP-04 — `feat(graph-render): report frame-coalesced cameras and support embedded rectangles`
2. WP-05 — `feat(canvas-layer): share world-space Dioxus cards and migrate flow parameters`

The shared layer lives outside `editors/` to satisfy the extension assembly
boundary. Flow's sidecar preserves its schematic; future node-kind views can
supply `CanvasItem` children and use embedded rectangles. P-227 fixes fetched
content versions for repeated Generate, found by the required MTK browser check.
The extension contribution contract remains deliberately deferred. Verification
commands, including optional Julia simulation limits, are in `HANDOFF-from-codex.md`.

### Lane C: flow editor and Julia

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 09 | **Lenticulum library**: edge directions, its codegen, a live graph source from a Julia process | moonkale-julia, `ext-api/flow.rs` ★ | 08 | L | a Lenticulum model built, run and drawn |
| 10 | **Run a model from the editor**: Julia process, progress, results back as nodes | moonkale-julia, `editors/flow`, terminal service | 08 | M | mtk/rxinfer "Run" buttons with results in the panel |

### Lane D: data and tables

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 12 | **Supabase table editor study**: requirements only, no code ([[Scrutiny]] rules). Taken and adapted items go into [[Table Editor]], rejected ones into [[Scrutiny]] | docs only | — | S | both pages updated; Daniel reviews the rejections |
| 16 | **Schema view**: tables as nodes with one port per column, foreign keys as wires, using the canvas layer | `editors/table` or a new extension | 05, 12 | M | schema suite on the fixture's SQLite and DuckDB |
| 17 | **Postgres/Supabase source** (stub today) | `sources/sql` | — | M | read-only Postgres in CI (service container) |

### Lane E: the code graph (North Star)

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 18 | **Unison codebase as a graph source**: definitions, types and the dependency DAG, content-addressed (`NodeId::from_content`). Built alongside Sophia (WP-68), not replaced by it (Daniel, 2026-10-17; Sophia SR-23). **Implemented 2026-10-17:** default-off `unison`, read-only bounded UCM HTTP snapshots, schema fixture and native renderer-payload test; no new shared kinds; watch/edit/dialect later | new `sources/unison` | — | M | a Unison codebase opens as a source and draws in the graph view |
| 19 | **Annotations layer** ([[Annotations]]): typed annotations with provenance, shown as engine layers, including **proof** annotations (equivalence, implication, memory safety, safe concurrency) with their checker, the versions checked and stale state ([[North Star]] §7) | `moonkale-core` ★, ext-api, graph view | — | M | annotations on index nodes, toggled as layers |
| 20 | **A Datalog dialect** over graph sources: rules and queries, results lifted into nodes and edges, shown in the table and graph views | new crate, `Query::Text` dialect | 19 helps | M | rule queries over the index fixture |
| 21 | **Persisted, incremental index in a Sophia store** ([[ADR-0029 Sophia stores the code graph]], 2026-10-23; replaces the Recoco/Thread direction): the index writes definitions, content ids and edges into a Sophia store per opened folder under `.moonkale/`, a derived cache of the files, behind the `sophia` feature. Interface agreed with the Sophia session. **Prerequisite done 2026-10-23:** shared `binding`/entity paths, Julia ownership and Rust/Python module/impl/class naming in `moonkale-content-id` (SPEC-009 §8); naming golden data, unchanged v7 ids. **SR-145 follow-up 2026-10-24:** depth guards replaced by heap-stack passes and total byte/work budgets; `modules_around`/`locate` exported for Sophia, depth-100,000 regressions. **Folder integration implemented 2026-10-24:** derived SQLite folder cache, manifest-hash reopen, atomic debounce batches and bounded owner retries, shared module-aware Julia identities, extra read-only Source with stale-file fallback; hermetic acceptance tests. Verification and repository measurements in [[Indexing]]. Conventional Rust file modules; custom target/`#[path]` trees remain follow-up | `services/index`, `sources/sophia` | 68 | L (split per acceptance test in [[External Code Intelligence Projects]]) | reopening reuses the store; a one-file change rewrites only that file's facts; deleting the store loses nothing |
| 22 | **Calls and references**: explicit folder import resolution implemented 2026-10-28 (codex), alongside existing same-file resolution; unique Rust/Python/Julia targets only, provenance, batch invalidation and Sophia file-owned annotations. See [[Indexing]] for conservative syntax limits | `services/index`, `sources/sophia` | — (coordinate with 21) | M | multi-file calls/references, ambiguous/glob/external/shadow/stale fixtures; fresh/incremental cache equivalence |
| 65 | **Code graph schema, steps 1–2** ([[Code Graph Schema]] §10): the shared kinds and `Definition` nodes (today's `Symbol` migrated, with `def_kind`), location ids for definitions, `Contains`/`Defines`/`Names`, for Rust, Julia and Python | `moonkale-core` ★ (kind constants), `services/index` | — | M | the index fixture yields `Definition` nodes with stable location ids across body edits |
| 66 | **Content ids** ([[Code Graph Schema]] §4): the normaliser per core language, BLAKE3 over canonical bytes, mutual-recursion components, behind a feature | `services/index`, `moonkale-core` | 65, 22 | M | the §9 fixture tests (rename, move, comment, body change, recursion); experimental v1 committed c564f15c, off by default |
| 67 | **Lossless syntax and printing back** (L1; [[ADR-0028 Files or the graph]] accepted B, 2026-10-15): trivia attached to tokens, structural edits as minimal text patches, Rust first; the `truth: files \| store` field on the source descriptor and the conflict path for graph-side edits | `services/index`, `code-view`, the document path, `moonkale-core` ★ (descriptor) | 65 | L | a rename and a move from the graph view leave every byte outside the edit unchanged; slice 1 implemented: source truth + default-off pure Rust snapshots/plans; slice 2 adds bounded revision-aware document proposals and typed conflicts; slice 3 adds experimental desktop/web graph controls, previews and explicit conflict/recompute handling; slice 4 adds reference-aware rename through LSP; slice 5 adds complete same-folder multi-file proposals, coordinated history and explicit per-file saving |
| 68 | **The Sophia source** (`sources/sophia`; was "a base Sophia", Daniel 2026-10-15). Sophia itself is built in its own repository (sophia-89 session; specs SPEC-001…005, drafts 2026-10-20). Moonkale's part is a thin adapter over Sophia's `sophia-interface` crate implementing `Source` per SPEC-004 and [[Code Graph Schema]] §4/§5/§11: `truth: Store`, family `Graph`, the existing `Op` set (no new variants), read-only `sql`, polling `changes_since`, a reader id given once at open, and the `sophia:Settings` profile node. Depends on `sophia-interface` by git rev. **Implemented 2026-10-20** at rev 404b332b (edit tokens), 202e137a (`query` dialect, `examples/edit_loop.rs` for B-15), 4c2aaab3 (desktop-check fixes), bed1e02e (P-229: `all` on large stores), cafe940e (SPEC-009 folder store, wasm read path, SP-015), c3c48e02 (file facts follow their files): default-off `sophia` feature, `*.sophia` opener, §9 items 1–6 tested through `Source`, graph payload test | new `sources/sophia`, graph panel (show `Name` nodes for store sources) | 18 helps | M | SPEC-004 §9: the sample store draws; a text edit moves the name to a new content id; a parse error shows diagnostics and leaves the name; a rename arrives via `changes_since`; a profile switch reprints with no id change; `sql` returns a table + subgraph and a write is refused |
| 69 | **The Rust editor's toolbar** ([[ADR-0027 Simple by default]]): at most 4 visible controls (Save, Reload, Wrap, the gear), the rest in a keyboard- and touch-reachable ⋯ menu, the cursor word off its own row; plus the preview typing cost it exposed (P-211) | `code-view` (native panel, surface, presentation) | — | M | done 2026-10-17 (codex): toolbar-icons and the native suites assert the limit and the menu; live-preview-long passes in a dev build |

Later in lane E, after a structure editor exists:

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 30 | **Declarative rendering settings** ([[North Star]], "Proposal: declarative rendering settings"): a `[render]` settings schema (keywords, index base, blocks, type annotations, macros, operators), and projections over typed nodes that parse back. First as a design note with the invertibility rules and the index-base case worked out; code only after WP-18/19 give typed nodes | settings schema, a projection crate, the code view | 18, 19; a structure editor | L (design first: S) | design: the schema, the invertibility rules, and three worked examples (`fn`/`function`, 0/1-based index, collapsed macros) reviewed by Daniel |

### Lane F: platform, security, upkeep

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 23 | **Security issues** #15 (project-fs races, data loss), #18 (SSH), #20 (server batch) | `sources/project-fs`, `services/remote`, `server` | — | M (one per issue) | the issue's repro as a test, closed |
| 76 | **Dependency advisories — done 2026-12-22** (issue #49, [[Audit 2026-12-22]] finding 3, high): serde_json ≥ 1.0.157, wasmtime ≥ 48.0.12, the yanked serde crates; stale exceptions removed | `Cargo.lock`, `deny.toml` | — | S | `tools/check-security.py rust` passes without new exceptions |
| 24 | **Android**: specs [[028]] (vault export/import, SAF folders) and [[029]] (name and icon from configuration) | `mobile` | — | M | on the S10e (release APK) |
| 25 | **Projects** (spec [[003]], R-40) and cross-source links (R-16) | shell, state store | — | L | per the spec |
| 26 | **CI breadth and flakes**: more browser suites in CI, the `stores` tree-row flake, `live-preview-long`'s noisy bound. WP-26 native CI addition (2026-10-17): advisory Windows/macOS platform tests and default distribution check implemented; first GitHub runs pending, see [[How to Write Tests]]. Cold-cache C++ builds have a 30-minute startup budget (2026-10-29), with a separate two-minute launched-backend limit and thread/log diagnostics; P-209 adds one bounded retry for inactivity only, isolated process cleanup and per-attempt logs/diagnostics after a separate 2026-10-16 stall just after tooling installation | `.github`, `packages/web/tests/e2e` | — | S | named suites in CI, three green runs in a row |
| 27 | **Status refresh**: [[Status]] still describes 2026-10-01 | docs | — | S | checked against the code |

### Lane G: publishing

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 29 | **Reader mode**, the server half: read-only sources, visitor caps, deep links | `server`, shell | — | M | a visitor without a token browses and queries a published folder |

**Not scheduled, way later:** WP-28, a stripped-down **static reader** web version ([[Publishing Sources]], "Revisited 2026-10-14"). The full web version stays the web target, and Quartz stays for the vault. No agent picks this up until Daniel schedules it.

### Lane H: knowledge graphs (RDF and layered memory), proposed

The frontend for oxilite and tiramemsu, using their crates as they are ([[Knowledge Graph Studio]]). It lives in its own repository, like moonkale-julia. Not scheduled.

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 31 | **An oxilite store as a source**: SPARQL in the table, CONSTRUCT/DESCRIBE in the graph view, read-only (KG-01, 08, 09) | new extension repo; `ext-api` source contract | — | M | a demo store queried and drawn in the browser suite |
| 32 | **A language-server contribution point**, then `oxilite studio-server` for SPARQL, Turtle, Datalog and Cypher; run, explain, pins (KG-03, 05, 06) | `services/lsp-local` (discovery), ext-api ★ | 31 | M | completion from the store's vocabulary in a pinned `.rq` |
| 33 | **Trust**: resource view, inferred badges, "why?" proof trees as annotations, live SHACL diagnostics (KG-12, 15–17) | the extension; annotations (WP-19) helps | 31 | M | the demo's deliberate SHACL violation shows at its line, with its proof |
| 34 | **Schema registry** view and edits through oxilite's registry API (KG-19–22) | the extension, graph view styles | 31 | M | the zoo/garden/common scenario from the spec |
| 35 | **Layered memory**: tiramemsu as a source, statement junctions, the two-clock control, conflicts, a fact's life, saved answers (KG-27–36) | the extension, `graph-render` ★ (junction styling) | 31 | L (split) | tiramemsu's README questions answered in the UI |

### Lane I: requests of 2026-10-14

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 36 | **Math: any delimiter, LaTeX or Typst per formula, a normaliser** ([[Math Delimiters and Renderers]]) | a shared math parser (library), `editors/markdown`, `packages/js/milkdown`; the native preview (codex) | — | M | the acceptance list in the spec |
| 38 | **Live runs** (LT-10, 12, 13): `Moonkale.jl`, a live source, run records (a core service, shared with WF-02) | moonkale-julia, a new run-record service, `editors/flow` | 08 | L (split: run records / Julia side / drawing). **Design:** [[ADR-0034 Run records]] (accepted). **Run records built 2026-12-25** in `moonkale-state` (`runs.rs`). **Both ends of the line built 2026-12-25**: `Moonkale.jl` (in moonkale-julia) prints a run's state, `packages/services/live` keeps the recent steps and writes the record ([[ADR-0035 What a running model sends]], accepted). **Drawing and scrubbing built 2026-12-25:** a run in a Moonkale terminal shows its values at the blocks of its flow, with a slider over its steps ([[ADR-0036 A run is found in a terminal]], accepted). **The record built 2026-12-25:** the opt-in Runs extension keeps every run a terminal shows and lists them ([[ADR-0037 Runs are recorded by an extension]], accepted). Next: a recorded run on its flow and two runs side by side (LT-13), values inside subsystems and messages on wires, the scrub cursor in plots (WP-40); and RxInfer's callbacks connected to `Moonkale.jl`, which needs RxInfer installed (Julia's package server was not reachable from the cloud session of 2026-12-25) | an RxInfer run streams beliefs onto the graph and scrubs |
| 39 | **Debugger**: a DAP service and an opt-in debug panel ([[Debugger Requirements]]), after the model debugger | new `services/dap`, a new extension, code editor decorations | 38 (model debugger first) | L | breakpoint, step and inspect in Rust and Julia |
| 40 | **Plot extension — quick look done 2026-10-31 (codex, validated by Claude); step 2 done 2026-11-18 (agy, finished and reviewed by Claude): source aggregation (PLT-11), `.plot.json` specs (PLT-04), SVG export** ([[Plotting Requirements]]): the quick look first (PLT-01 to 03, 06), then live plots (PLT-09): done 2026-11-18 (Claude) for file-backed SQL sources (tables and plots follow a growing CSV or SQLite run in place); the scrub cursor (LT-12) waits for WP-38's run records; PDF/PNG export needs a new dependency (Daniel) | a new extension, `editors/table` (Plot action) | — | M | a table result plots in one action; a selected point selects its row |
| 41 | **Workflow runner** ([[Workflow Automation (n8n, Windmill)]]): run records and re-run from a step first | the run-record service (38), `editors/flow` | 38 | L | a three-step flow runs on file change, and each step's output is inspectable |
| 42 | **Databento market data** ([[Trading with Databento]]): the source with cost estimates and a local cache, typed schemas, symbology; then order-book views and replay | its own repository; WP-15 (typed cells), WP-40 (plots), WP-38 (runs) | 15, 40 | L (split) | a cached day of CME futures in the grid and as candlesticks, replayed |
| 43 | **Multibuffers over nodes** ([[Editor Prior Art (Obsidian, VS Code, Zed)]]): one editable buffer of excerpts from files, rows and code-graph definitions | `code-view`, the code editor (codex's lane) | 03 | L | references to a symbol edited in place across three files |
| 44 | **JSON Canvas** read and write on the graph engine with canvas components | the canvas layer (WP-05), a new view | 05 | M | an Obsidian `.canvas` file opens, edits and saves back unchanged where untouched |
| 45 | **Statistical logic programs in the flow model** (LT-24 to LT-29): relation and rule kinds, lifted/ground expansion, derivation graphs, a query box | `ext-api/flow.rs` ★, `editors/flow`, the Datalog dialect (WP-20) | 37, 20 | L | a small weighted program answers a query with its proof graph |
| 47 | **Security hygiene in CI** — implemented 2026-10-17, awaiting coordinator review: blocking Rust auditors with shared dated exceptions, all six JS lockfiles, 63 vendored hashes, two non-blocking nightly 60 s parser targets; P-212 first CI crash now contained at production Markdown boundaries with four regression seeds; 216 code-view and five agent tests pass with supported registry-write bypass; browser gates pending; the planned math normaliser still needs a target when built | `.github`, `deny.toml`, `tools`, standalone `fuzz/` | — | S | New Rust advisory/yank or high/critical npm advisory fails; existing findings explicitly deferred, no upgrades; [[Security]] |
| 48 | **Participants, roles and agent tasks** ([[Shared Work]] SW-01 to 08): roles per session, agents with sponsors, a task queue, an approval inbox, attribution, budgets | server (accounts first), shell, `editors/agent`, the entity log | accounts on the server; 46 | L (split) | two people and an agent in one session, the agent's writes approved from the inbox |
| 49 | **Proposals and optimistic writes** (SW-20, 21, 23): first text slice done and validated 2026-10-30 (codex); exact read versions, session review inbox, selected-file review, coordinated buffers, ordered file saves and Sophia checked file transactions. WP-14 adds typed SQL rows; current author/time metadata and durable multi-agent inbox remain later work | `moonkale-core` ★ (write API, R-41), `sources/*`, a review view | — | L | text slice: proposals.mjs, selected-file review, stale conflict/re-review, atomic buffers and Sophia transactions pass; SQL acceptance passes with WP-14 |
| 50 | **Comments** ([[Annotations]] steps + SW-30, 31, 34): threads on text, nodes, flow blocks, cells; rich rendering; `@agent` mentions later | `moonkale-core` (Annotation kind), ext-api, editors, the state store | — | M | a comment on a flow block and one on a table cell, both found in the Annotations panel |
| 51 | **Git sync and text conflicts — done 2026-10-29 (codex)** ([[Version Control Requirements]] VC-06, 07): reviewed sync, system credentials, exact-commit leases and reusable three-way text hunks; binary/mode conflicts use external Git; SW-21 adapter remains WP-49. Twelve Git/model tests, all gates, the full browser feature matrix and private desktop acceptance pass | `extensions/git` | — | M | a rebase conflict resolved in the view and pushed |
| 52 | **Git everyday — done 2026-10-29 (codex)** (VC-03, 05, 09, 10, 11): text hunks/lines both ways, reviewed branches/stash/reset/reflog recovery, shared Rust/CodeMirror blame gutter; P-237 stash cleanup regression | `extensions/git` | — | M | 24 Git tests, git/git-sync/git-everyday, both gutters, all AGENTS gates and the reconciled 59-case browser feature matrix pass |
| 53 | **A version-control trait, semantic diffs, then Jujutsu** (VC-20, 21, 23): history of a node; flow and table diffs; jj as the second system | `moonkale-core` ★ (the trait), `extensions/git`, `editors/flow`, `editors/table` | 51 | L | a flow diff drawn on the canvas; the same views on a jj repository |
| 54 | **Tools as actors** ([[Shared Work]] §5, SW-40 to 45): provenance on derived data, derived marked and stale, tool writes as proposals | `moonkale-core` ★ (provenance), the index, LSP, the flow libraries' codegen | 21 helps | L | a parser's symbols marked stale after an edit and fresh after the reparse; a codegen run reviewed as a proposal |
| 55 | **The benchmark runner** ([[Benchmarks]]): the bench lock, the results database, the existing benchmarks moved in, then the frame gates and the no-growth test | `packages/web/tests/e2e`, a small runner | — | M | BM-04, 09, 11 and 25 recorded in the results database on a quiet machine |
| 58 | **egui comparison spike**, only if revisited ([[egui and Dioxus]]): one egui app with the table grid and the graph engine, measured against the Dioxus panels | a throwaway crate | — | S | the benchmark numbers side by side, and a verdict |
| 59 | **Linked panels** — **done 2026-10-29 (codex)**, steps 1–5; model/session tests, browser acceptance, private desktop, all AGENTS gates and the full CI browser feature matrix pass; cross-window membership/navigation follow-up validated 2026-10-30 (gates, reconciled 62-case matrix, real card drag and private desktop); step 6 remains later work ([[Linked Panels]]): link groups (lead and followers) in the session, tab stripes and markers, graph panel instances per group, Open with context, selection sync | `ext-api` (link model), shell, `editors/graph`, `editors/markdown`, `editors/table`, `editors/flow` | 46 (groups live in the session) | M | `linked-panels.mjs`: two groups with their own local graphs, marked, surviving a reload |
| 62 | **3D on monitors and in headsets** ([[3D Graphs on Monitors and in Headsets]]): meaningful depth, billboard labels and click-to-fly; a camera with several views (side-by-side and anaglyph first); text in 3D and ray picking; then OpenXR (SteamVR, Monado) and WebXR | `graph-render` ★, `editors/graph` | — (a headset from step 4) | L (split per step) | the XR budget: 90 Hz with both eyes at 10 k nodes |

### Lane J: requests of 2026-10-29 ([[Agents in the UI and on the Graph]])

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 72 | **Share cursor, pointer and keyboard** (AU-10 to AU-14): two buttons, off by default, a visible indicator and one Stop sharing command; follow mode; the keyboard grant after accounts | presence (server hub), shell, editors, graph view | 71; accounts (SW-02) for the keyboard grant | M | position-sharing slice done and validated 2026-10-30 (codex), with all gates, the CI/default-graph browser matrix and an inspected two-window desktop check: opt-in carets/selections, 2D graph pointers, follow, indicator, Stop and requested announcement; AU-12 keyboard grant remains after accounts |
| 73 | **herdr adapter** (AU-30 to AU-32), optional and off by default: herdr panes in the terminal panel, working/blocked/idle states on tabs and in the overview, "Run agent here" | a new extension, the terminal panel | 71 | M | with herdr installed, a pane attaches, shows its state and survives closing Moonkale; without herdr the extension only says so |

## What only Daniel decides

Only fundamental decisions ([[Running Several Agents]], "Decisions while agents run"); the coordinator decides the rest. Batched, not blocking. Each package keeps working on its other parts until the answer arrives.

**Open fundamental questions:** none at the moment.

**Decided by the coordinator (2026-10-14), formerly listed here:**
- **The second wave's order:** WP-46 sessions, then WP-50 comments, then WP-55 benchmarks, then WP-40 plots, WP-13 pushdown, and WP-37 plates once WP-08 lands. Sessions come first because comments, run records and the memory decision all key by session.
- **WP-14's writes go through the policy gate,** like agent writes: the gate classifies every write, a person's own edit is allowed without a prompt, and an agent's is a proposal (SW-23). One mechanism, not two.
- **WP-18's fixture:** a small Unison codebase created in the test from scratch (a handful of definitions, one rename, one dependency chain), not a downloaded one, so the test is hermetic.
- **WP-12:** the Supabase study's rejections become final through review by the coordinator, under the [[Scrutiny]] test. Daniel can always overturn an entry.

### WP-26 structural-edits selection race (2026-10-17)

CI [39050073252 attempt 1](https://github.com/MathStruct/Moonkale/actions/runs/39050073252/attempts/1),
jobs 117446675535 (attempt 1) and 117449161202 (attempt 2) both passed the first five CodeMirror structural-edits steps, then
timed out in `selectNode` while beginning the move test after save/undo/redo.
A source/index graph refresh can replace the pinned test graph before its click.
The suite now waits for rendered frames and retries real pointer selection with
fresh index IDs and coordinates inside the existing 30-second bound; the exact
selected-node assertion remains. Local browser verification has not been run; three consecutive CI passes remain due.
Code-view unit tests can run with dioxus-code's supported `DOCS_RS=1` asset-generation
bypass in the read-only registry sandbox; normal browser asset generation still
requires a writable registry.
