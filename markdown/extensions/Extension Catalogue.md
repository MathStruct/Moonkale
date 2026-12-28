---
title: "Extension catalogue — current, planned, core or separate"
description: Every extension Moonkale has and every one it plans, with tier, crate, platform fit (desktop / web / mobile), what each needs from outside (server, binary, network), what should stay core and what belongs in a separate repository — and a critique of how much of the core could become extensions.
tags: [extensions, moc, architecture, reference]
---
From `Prompt15` (2026-09-19). **Rule: whoever adds, removes, retiers or moves an extension updates this page in the same change.** Mechanism: [[Extension System]]; writing one: [[Writing an Extension]]; where they come from after install: [[Publishing and Platforms]], [[Android Extensions and Bundling]].

Tiers ([[Extension System]]): **core** — always on, cannot be disabled; **optional** — on by default, can be switched off in the *Extensions* panel; **opt-in** — off until enabled. *Static* = a Rust crate compiled into a build and listed in `moonkale_distribution::default_extensions()` (one Cargo feature per optional extension, Milestone 18 phase 4.1; the shell's own four come from `moonkale_shell::builtin_extensions()`); *wasm* = a module loaded at runtime (JSON ABI v1: commands and agent tools only).

Platform columns: ✅ works · ⚙️ works through the server (the web client's process has no PTY/binaries/drivers; the server has) · ❌ not available · ⏳ compiles, not wired. The phone today has no server behind it, so anything that needs a process, a binary or a network driver is ❌ there until it talks to a hub.

## Current (Milestone 17; line counts 2026-10-01)

Milestone 14 added the Rust code editor next to CodeMirror ([[Code Editor Implementations]]). Since Milestone 13 an extension can contribute its own **settings** (`Extension::settings`), shown under its row in the Extensions panel: the code editor (wrap), markdown (Rich by default, typography), the terminal (shell), the agent (policy, run on the server). Since Milestone 15 Settings no longer lists extensions at all; it keeps what is nobody's alone — the saved agents ([[Agent Sessions and Profiles]]), search, the *Which extension* selectors (code editor, terminal), keybindings, You.

| id | name | crate (lines) | tier | contributes | desktop | web | mobile | needs from outside |
|---|---|---|---|---|---|---|---|---|
| `explorer` | Explorer | `shell/explorer.rs` | core | side panel: sources, tree, file ops, context menu, drag-move, vcs/presence marks | ✅ | ✅ | ✅ | — |
| `search` | Search | `shell/search.rs` | core | side panel: hybrid search, replace | ✅ | ✅ | ✅ | embeddings need an LLM provider (optional) |
| `settings` | Settings | `shell/settings_panel.rs` | core | panel: saved agents, search, which-extension selectors, keybindings, You (Milestone 15) | ✅ | ✅ | ✅ | — |
| `dev.moonkale.extensions` | Extensions | `shell/extensions_panel.rs` | core | panel + activity-bar entry (Milestone 12): built-ins by tier with toggles and permissions, installed wasm modules | ✅ | ✅ | ✅ | — |
| `dev.moonkale.editor-code` | Code editor | `editors/code` + the component crate `code-view` (1 505; split in Milestone 18 phase 4.1, Markdown's Source mode uses `code-view` too) | core | editor for every text node; CodeMirror by default, Rust through the backend setting even in minimal distributions; LSP hover/definition/completion/rename/actions/references; presence gutter | ✅ | ✅ (LSP ⚙️) | ✅ (LSP ❌) | LSP servers on `PATH` (desktop) or on the server; CodeMirror bundle |
| `dev.moonkale.editor-code-native` | Code Editor (Rust) | `editors/code-native` (313) | **opt-in** | the JS-free code editor (Milestone 14): editor-core + Dioxus, tree-sitter in Rust/wasm for every core language incl. Lean, Nix, Typst; revisioned save/history, LSP, search/folds, Markdown decorations and default-off Rust/Python/Julia documentation previews. `editor.implementation = "native"` activates it unless explicitly disabled; backend choices stay per document. WP-69 gives it four toolbar controls (Save/Reload/Wrap/⋯), palette commands, and a gear inside ⋯ for shared wrap/indentation/width preferences. Named input, bounded live caret/selection context, keyboard focus escape and native AT-SPI/browser accessibility checks are implemented; desktop FPS/Android/default cutover remain open | ✅ | ✅ | ✅ | `dioxus-code` + `arborium` (two crates, MIT) |
| `dev.moonkale.editor-markdown` | Markdown & links | `editors/markdown` (987) | optional | rich (Milkdown) + source editing, backlinks/Links panel, Typst preview | ✅ | ✅ (Typst ⚙️) | ✅ (Typst ⏳: `compile_typst: None`) | Milkdown bundle; the `typst` crate (in-process; server on web) |
| `dev.moonkale.editor-graph` | Graph | `editors/graph` + `graph-render` (930 + 2 340) | optional | the graph panel (2D/3D, wgpu, Barnes–Hut), stack-trace graphs; opt-in Rust declaration/move previews and complete same-folder reference-aware Rename on desktop/web (grouped buffer history and explicit per-file saves) ([[Rust Lossless Syntax and Patches]]) | ✅ (WebKitGTK: GL) | ✅ | ✅ (WebGL2, P-089) | a GPU context in the webview |
| `dev.moonkale.editor-image` | Image viewer | `editors/image` (359) | optional | viewer for png/jpg/gif/webp/svg/bmp/ico/avif: fit/zoom/pan, SVG source | ✅ | ✅ (bytes via `/api/sources/fetch_bytes`) | ✅ | — |
| `dev.moonkale.editor-table` | Table | `editors/table` (242) | optional | editor for SQL/graph sources: schema, queries, Datalog over any source's graph (WP-20), typed SQL cell edits and reviewed row proposals (WP-14) | ✅ | ⚙️ | ⏳ (no drivers in the mobile build) | drivers: SQLite, DuckDB, Turso (`sources-sql`), LadybugDB (Linux, `sources-graph`), redb (`sources-kv`) — compiled into desktop and the server, not extensions yet; HelixDB and RocksDB are opt-in build features (`helix`, `rocksdb`) since 2026-10-19, off in the release builds |
| `dev.moonkale.plot` | Plot | `extensions/plot` | optional (on by default: lightweight, general table exploration) | linked SVG plot panel; Plot in result ⋯ and palette (Ctrl+Alt+D); line, scatter, bar, histogram; no rail entry | ✅ | ✅ | ✅ (held results) | — |
| `dev.moonkale.editor-terminal` | Terminal | `editors/terminal` (441) + `terminal`, `terminal-pty`, `trace` | optional | terminal panel (xterm), trace → graph | ✅ | ⚙️ | ⚙️ (a server's shell, Milestone 12) | a PTY; xterm bundle |
| `dev.moonkale.editor-terminal-native` | Terminal (Rust) | `editors/terminal-native` (634) | **opt-in** | the JS-free twin (Milestone 12): a `vt100` screen rendered by Dioxus, keys encoded in Rust, colours, scrollback, Ctrl+click links; same backends. `terminal.implementation` picks, or a chooser asks when both are on | ✅ | ⚙️ | ⚙️ | a PTY (desktop) or a server; `vt100` |
| `dev.moonkale.editor-agent` | Agent | `editors/agent` (1 765) + `llm` (3 040) | optional | chat panel, versioned text proposals and one local session review inbox (WP-49 first slice), tools under the policy gate, transcripts as pages, MCP for external agents (server); **server sessions** (`agent.on_server`, Milestone 12) that finish without a client; the **`claude-code` provider** (the `claude` CLI on the subscription); **sessions** (Milestone 15): any number at once, each on a saved agent, history in the folder ([[Agent Sessions and Profiles]]) | ✅ | ⚙️ | ⚙️ (server sessions when connected) | an LLM provider: Claude Code / Anthropic / OpenAI-compatible / Ollama / mock, keys via `SecretRef` |
| `dev.moonkale.editor-flow` | Flow editor | `editors/flow` (596) | opt-in | editor for `*.flow.json`: typed ports, block libraries from other extensions | ✅ | ✅ | ✅ | — (`dioxus-flow`) |
| `dev.moonkale.lux` | Lux.jl model assembler | `julia/` (its own repository from Milestone 18 phase 6.4 to [[ADR-0039 moonkale-julia lives in this repository again]]; behind the distribution's off-by-default `julia` feature) | opt-in | a block library for the flow editor + Julia code generation | ✅ | ✅ | ✅ (generate only) | Julia + Lux.jl to *run* the generated model (never from Moonkale yet) |
| `dev.moonkale.ext-lenticulum` | Lenticulum library | `julia/` (WP-09b; the `julia` feature, like the Lux row) | opt-in | factor graphs with Gaussian priors, linear-Gaussian factors and sums in the flow editor, generating a belief-propagation run whose values show on the variables, energies on the factors and messages on the wires | ✅ | ✅ | ✅ (generate and *Run*) | Julia + Lenticulum.jl to run |
| `dev.moonkale.git` | Git | `extensions/git` (1 051) + `ext-api/git.rs` | optional | Changes panel, diff panel, reviewed sync and everyday Git, shared ext-api three-way conflict review, history as a graph, vcs marks | ✅ | ⚙️ | ❌ (no `git`) | the `git` binary (feature `cli`) |
| `history` | History | `extensions/history` (its own crate since Milestone 18 phase 4.2; feature `history` of the distribution) | optional | entity-log panel: events, text at any event, compact, restore | ✅ | ✅ | ✅ | — (the host's state store, table `events`; was `.moonkale/history.jsonl`) |
| `dev.moonkale.review` | Review | `extensions/review` + `moonkale-learning` (feature `review` of the distribution) | **opt-in** | flashcards and exercises of the MathStruct sites (WP-81): a day's cards, open ones, hints, undo, history exchanged with the learning app as a file | ✅ (built, not tried) | ✅ | ⏳ (not tried) | mathstruct.org for the cards; the client-local store, table `learning` |
| `org.example.wordcount` | Word count | `extensions/wordcount` (164) | wasm example | two commands / agent tools | ✅ (wasmtime) | ✅ (browser runtime or server) | ❌ (no runtime yet) | the module file |

WP-18 (2026-10-17): `sources/unison` is a **source driver**, not an extension manifest. The default-off `unison` distribution/platform/server feature registers local `*.unison` codebase roots; store-backed namespaces, names and definitions draw through the existing Graph panel. UCM 1.5 is a runtime dependency only; read-only snapshots, no watch/write/dialect. See `packages/sources/unison/sources-unison.md`.

WP-68 (2026-10-20): `sources/sophia` is a **source driver** too. The `sophia` feature (default-on desktop/mobile and implied by the server feature since ADR-0030, 2026-10-26) registers `*.sophia` Sophia stores (SQLite), editable as text through Sophia's `sophia-interface`. See `packages/sources/sophia/sources-sophia.md`.

Not extensions but wired as platform capabilities (`WorkspaceConfig`): presence (web + desktop hub; mobile `None`), the wasm runtime, secret store, settings store, folder picker. They are candidates for extension status only where a contribution point exists.

## Planned (documented in the vault, not built)

| extension | design | tier | where it should live | needs |
|---|---|---|---|---|
| `lang-rust`, `lang-julia`, `lang-c`, `lang-ts`, `lang-go`, `lang-lean`, `lang-nix`, `lang-pixi`, `lang-sql`, `lang-cypher`, `lang-helixql`, `lang-typeql`, `lang-graphql`, `lang-json`, `lang-toml`, `lang-markdown`, `lang-typst` | [[Core Languages]] | core (data-only: grammar, queries, LSP command) | this repo, `packages/extensions/lang-*` | the highlighting channel first |
| `tabs` (Rust), Typst math + CeTZ fences (Rust via `typst`), `mermaid` (JS, lazy), `tikz` (desktop only: native TeX or TikZJax) — all through a fence-renderer contribution | [[Markdown Diagrams and Math]] | tabs/typst-math: optional; mermaid/tikz: opt-in | tikz in a separate repo (heavy wasm), the rest here | TeX on `PATH` for tikz's native backend |
| Annotations (comments on nodes/ranges, GitHub issues import) | [[Annotations]] | optional | this repo | host tokens for import |
| `notebook` — `.ipynb` viewer/editor (no new deps) + kernel execution behind a `kernel` feature (pure-Rust ZeroMQ; ipykernel, IJulia) | [[Notebook Editor]] | opt-in | this repo; desktop/web/phone view, desktop + server execute | Jupyter kernels installed |
| Unicode input tables | [[Unicode Input]] | core (Julia + Lean tables) | this repo (`shell/assets/unicode`) | the `unicode` contribution point |
| Claude Code — Level 2, the IDE bridge (lock file, WebSocket MCP, `openDiff`) | [[Claude Code Extension]] | opt-in | this repo; Level 3 (the provider) shipped in Milestone 12 inside `moonkale-llm` (feature `claude-code`) | the `claude` binary |
| HelixDB source — **embedded mode built in Milestone 17** inside `sources-graph` (git dependency); HTTP mode open | [[002]] | — | candidate for `moonkale-sources-extra` once source openers exist | the published crate |
| Postgres / Redis / TypeDB / FalkorDB sources (Turso, redb and RocksDB embedded: built in Milestone 17) | [[Data Sources]] | opt-in | separate (`moonkale-sources-extra`) | a running server each |
| Remote folder (SSH), git-host repositories, API (OpenAPI) sources | [[Projects and Sources]] | optional | this repo (sources are core-adjacent) | ssh / tokens |
| Julia REPL, LanguageServer.jl, Lean infoview | [[Core Languages]] | opt-in | `julia/`, `moonkale-lean` | Julia / Lean toolchains |
| Julia depot read-only source (`Project.toml`/`Manifest.toml` → `~/.julia/packages`), ModelingToolkit Simulink-like editor, **Lenticulum.jl factor-graph editor and live viewer** + `Moonkale.jl` companion | [[Julia and Lenticulum]] | opt-in | `julia/` — never in the standard web build | Julia; a running Julia session for live state |
| **Knowledge Graph Studio**: the frontend for oxilite (RDF, SPARQL, reasoning, SHACL, schema registry) and tiramemsu (layered, bitemporal memory), on their crates as they are; plus a language-server contribution point for `oxilite studio-server` | [[Knowledge Graph Studio]] (proposal, 2026-10-14) | opt-in | its own repository | the `oxilite` and `tiramemsu` crates; `oxilite studio-server` for language features |
| Plain-text tier for huge files, coarse graph tier | [[Case Selector]] | core (backends, not extensions) | this repo | — |
| Remote runtime on the phone for wasm extensions + "Install from URL" | [[Android Extensions and Bundling]] | core mechanism | this repo | — |

## What should be core, what should be a separate repository

The longer discussion, with criteria and the open placements for the October 2026 requests, is [[Core and Extensions]]; the cases it should be argued from are collected in [[Use Cases]].

**Core (this repository, every build):** Explorer, Search, Settings, History; the code editor, Markdown & links (+ Typst preview), Graph, Table, Terminal, Agent (with the provider library), Git, **the Flow editor** (a generic editor for `*.flow.json` with typed ports — the block libraries are what make it domain-specific, and those can live elsewhere); the core language packs; the Unicode tables. Criterion: everything a person needs to *edit code and notes and look at their data* on the first day, with no toolchain beyond Moonkale itself.

**Separate repositories (under `MathStruct/`):**

| repo | contents | why separate | how it plugs in |
|---|---|---|---|
| `julia/` (`moonkale-julia` from 2026-10-03 to 2026-12-27) | the Lux.jl, ModelingToolkit and RxInfer libraries and `Moonkale.jl`; later Julia REPL / LanguageServer.jl integration | in this repository again, self-contained so that it can move out ([[ADR-0039 moonkale-julia lives in this repository again]]) | a static Rust crate depending on `moonkale-ext-api` that contributes a `flow.library`; compiled into a build by a Cargo feature in the platform crates (below) |
| `moonkale-sources-extra` | Postgres, Turso, Redis/Dragonfly, TypeDB, HelixDB drivers | heavy and foreign dependency trees (git deps, C++), each needs a server to test; the core should build in minutes without them | `Source` implementations behind features; desktop/server opt in |
| `moonkale-lean` | Lean infoview, `lake` integration | toolchain-bound, small audience | same as julia |
| `moonkale-extension-template` | the wordcount wasm example, the guest crate scaffold | it is a teaching artefact, not product | copied by extension authors |

A separate repository does **not** mean "downloadable": static Rust extensions are still compiled into the binary (only wasm ones are loaded at runtime — [[Android Extensions and Bundling]]). The mechanism for external static crates is a Cargo feature per extension in the platform crates and a catalogue assembled *there*, which the core does not have yet (critique, next).

## Critique: how sleek is the core today?

What is good: the boundaries that exist are real — JS behind traits with a protocol per package, `Source` for every backend, `Provider` for every LLM, `Extension` + manifests + tiers for every panel, permissions on the wasm ABI; 129 native tests and 47 browser suites (2026-10; none run in CI); every crate under 4 000 lines. What is not yet sleek, in order of leverage:

1. **`ui` knows every extension.** *(Fixed in Milestone 18 phase 4.1: `moonkale-distribution` holds the catalogue, `ui` depends on `ext-api`, `core` and the protocol crates only.)* `packages/shell/Cargo.toml` depends on all eight editor/extension crates, on `api`, and on the SQL/graph driver crates; `moonkale_shell::default_extensions()` is the catalogue. So the "core" cannot be built without Lux, git, the agent — and an external crate (`moonkale-julia`) cannot be added without editing `ui`. **Fix**: the catalogue moves to the platform crates (`desktop`, `web`, `mobile`) or a small `distribution` crate that lists extensions behind Cargo features (`julia`, `git`, `agent`, …); `ui` depends only on `ext-api`. This is the single change that makes separate repositories possible.
2. **`ext-api::Workspace` is a 2 603-line object** (1 752 when this was written; 39 public signals in 2026-10) holding documents, sources, history, presence, cursor, browser-wasm, file ops, settings, restore, compaction. Every extension touches it, so every change risks every extension. **Fix**: services behind the facade (`documents`, `sources`, `history`, `presence`, `extensions`), each its own module with its own tests; the `Workspace` keeps the signals and delegates.
3. **Extension code that lives in the core**: the History panel (`shell/history.rs`) and the git *types* (`ext-api/git.rs`, there because the server needs them) belong to their extensions (`packages/extensions/history`; git types in the git crate behind a `types` feature). The Explorer knows DuckDB/LadybugDB file extensions by calling the driver crates — that should be a **file-opener contribution** (`opens: [".duckdb", ".csv"] → source`) so the core has no driver knowledge.
4. **The server cannot be extended.** `api` (2 811 lines in 2026-10) holds the routes for git, LSP, terminal, Typst, wasm, presence, MCP and the LLM relay; an extension that needs a server half (git, a database driver, Claude Code) has to patch `api`. **Fix**: a server-side contribution point — an extension crate with a `server` feature registers its routes/server functions; `api` becomes the host. Together with 1 this is what lets `moonkale-sources-extra` exist.
5. **The wasm ABI cannot contribute UI**, so every panel must be a static crate compiled into every build. Until the UI contribution model (`moonkale_shell::Tree`) exists, "sleek core + downloadable extensions" is only true for commands and agent tools. This is the long pole; 1–4 are cheap by comparison and worth doing first.
6. **Performance and bug surface, honestly**: the code paths that hurt are not the extension boundary — they are the whole-document-per-keystroke bridge (P-037), the `eval` handshake rules (P-047 family), and dx not rebuilding non-rsx changes (P-056). Splitting crates does not fix those; fixing P-037 does more for "performant" than any restructuring.

## Proposed steps — now scheduled as [[Milestone 18 - Library Refactor]] (phases 2, 4 and 6)
1. `distribution`/platform catalogue + `ui` without extension deps + Cargo features per extension (`--no-default-features` builds Explorer/Search/Settings/Code/Markdown/Graph only).
2. History → `packages/extensions/history`; git types → git crate; file-opener contribution replaces the driver calls in the Explorer.
3. Server contribution point; git/LSP/terminal/typst relays move into their crates behind `server` features.
4. ~~`packages/extensions/lux` → `MathStruct/moonkale-julia`~~ — **done in Milestone 18 phase 6.4**: it depends on `moonkale-ext-api` by git tag (`lib-v1` at `v0.1.0`, `ext-api-2026-10-12` since the pins); Moonkale pulls it by git behind `julia` and patches the contract to its own path; CI here checks the distribution with `--features julia`. The flow editor stays here. Since ADR-0020 it carries the Lux.jl block library and the ModelingToolkit one (acausal, domain-typed pins, `circuit.jl` codegen, the `mtk` extension); since ADR-0022 (v0.4.0) also the **RxInfer** one (a bipartite factor graph of variables and distribution factors, `inference.jl` codegen, the `rxinfer` extension); since ADR-0024 (v0.5.0) its kinds draw as symbols, and since v0.6.0 they carry captions. Back in this repository as `julia/` since 2026-12-27 ([[ADR-0039 moonkale-julia lives in this repository again]]).
5. `Workspace` split into services.

## Changelog of this page
- 2026-09-19 — created after Milestone 9 with 13 static + 1 wasm extension.
- 2026-09-20 — `editor-image` added (spec 008); planned rows for the Julia depot source, MTK editor and the Lenticulum editor ([[Julia and Lenticulum]]); markdown fence renderers (tabs, Typst math, Mermaid, TikZ), Annotations, and the Notebook editor.
- 2026-10-01 — vault refactor: line counts and Milestone 16/17 state updated; Turso/redb/RocksDB/HelixDB (embedded) built as sources inside the driver crates, not as extensions; the proposed steps are scheduled in [[Milestone 18 - Library Refactor]].
- 2026-10-19 — HelixDB and RocksDB out of the default desktop/server build: opt-in features `helix` and `rocksdb` (desktop, server, web); the release packages no longer open them (Daniel).
- 2026-10-20 — `sources/sophia` (WP-68): Sophia code stores as a default-off source driver, feature `sophia`.

WP-57 test fixture (2026-10-28): the shell's synthetic crash-test extension is
compiled only with `crash-test` plus debug assertions. It contributes no release
functionality; it exercises the guards and web panic overlay. Production built-in
extensions now use guarded callback/task helpers (see [[Crash Safety]]).

The crash-test fixture additionally requires `?crash-test` (native: `MOONKALE_CRASH_TEST`) so enabling the test feature does not change ordinary startup panels.
