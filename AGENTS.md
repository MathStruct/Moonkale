# AGENTS.md — start here

You are working on **Moonkale**, a graph-native code and knowledge editor in Rust and Dioxus 0.7. It opens folders and database connections, shows everything as one graph, and is driven by extensions. It runs on the desktop (Linux, plus macOS and Windows builds), the web (wasm client + server) and Android. Its long-term target is the [North Star](markdown/architecture/North%20Star.md): code as a graph in a database, Unison-like, where several languages, IRs, e-graphs and type systems live on one graph, proofs are annotations, and the code graph meets a knowledge graph. The near-term driver is the factor-graph editor for Lenticulum.jl ([Julia and Lenticulum](markdown/architecture/Julia%20and%20Lenticulum.md)).

`markdown/` is the design record (an Obsidian vault, published as the website). Read it before changing things; update it when you do.

## Read first

1. `markdown/Home.md`: the map of the vault.
2. Read `markdown/Status.md` for current work. Compare behaviour with accepted requirements before deciding whether to fix code or documentation.
3. Follow Daniel's assignment. For backlog selection, reservations and shared files consult `markdown/problems/Work Packages.md`. For parallel work read `AGENT-COORDINATION.md`. Historical assignments in the October plan do not reserve today's slots.
4. `markdown/architecture/Project Structure.md` and `markdown/Development.md`: crates, building, running.
5. `markdown/testing/How to Write Tests.md`, `packages/web/tests/e2e/README.md`: unit tests and the browser suites.
6. `markdown/specifications/README.md`: Daniel's small numbered specs, and the planned, unnumbered ones.
7. The ADRs in `markdown/decisions/`: the decisions that hold. Don't relitigate an accepted one without a new ADR.

## How the agents work together

- The current orchestrator integrates changes. Check the branch, base revision, dirty files and worktrees before assigning isolated writers. Preserve work in progress. Never switch to master just because this is the main checkout.
- **Target dirs.** Each worktree builds into its own `CARGO_TARGET_DIR` (for example `target/agent`). Never share another worktree's target dir. Never build in `/tmp`: it is tmpfs and too small.
- **Clean your target dir.** Every agent, Claude and Codex included, cleans up after itself: Dioxus builds grow a target dir by tens of gigabytes, and cargo never removes old states (the worktrees held 13–140 GB each on 2026-11-17). At the end of a session that compiled, run `du -sh` on your own worktree's target dir; over **30 GB**, `cargo clean` it (with the same `CARGO_TARGET_DIR`) and say so in your report. Clean only your own worktree's, never another's, and not while a build of yours is running.
- **Handoffs.** Notes between agents are untracked `*-from-<agent>.md` files in the receiver's worktree root (`HANDOFF-…`, `NEXT-…`, `REVIEW-…`). Read yours when you start.
- **Numbers.** ADR and P- numbers come from the reservation table in Work Packages. Problems go into `markdown/problems/Problem Log.md` with `markdown/templates/Problem Template.md`; decisions use `markdown/templates/ADR Template.md`.

## One coherent task at a time

Read the task and relevant status links. Complete related work packages together. Only the orchestrator updates shared status and backlog after verification. Follow the closing checklist in `markdown/Backlog/Backlog.md` and leave a fresh handover. For read-only requests leave the vault untouched.

## Before commit

Keep these local gates. Also inspect `tools/ci-changes.py` and `.github/workflows/ci.yml` for affected jobs including content-ID and dependency audits. For Sophia changes follow `sophia/AGENTS.md` as well. Report skipped checks. Complete independent review before integration. Keep existing publication permissions.

```sh
cargo fmt --all --check
cargo fmt --manifest-path fuzz/Cargo.toml --check   # the fuzz crate is its own workspace
python3 tools/check-deps.py        # layering rules
python3 tools/check-colors.py      # no hard-coded colours outside the theme
python3 tools/check-strings.py     # every UI string in en, de and zh-CN, every id used
python3 tools/check-frontmatter.py # vault pages' front matter parses (quote values containing ": ")
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p moonkale-distribution --no-default-features
cargo check -p moonkale-distribution --features julia
RUSTDOCFLAGS="-D warnings" cargo doc -p moonkale-core -p moonkale-ext-api -p moonkale-graph-render --no-deps
cargo check -p web --target wasm32-unknown-unknown --features web
```

Then the browser suites of what you touched:

```sh
MOONKALE_E2E=~/.cache/moonkale-e2e-<agent> PORT=<your port> packages/web/tests/e2e/serve.sh start
MOONKALE_E2E=… PORT=… packages/web/tests/e2e/run-all.sh <suite> …
packages/web/tests/e2e/serve.sh stop
```

## Rules that have bitten before

- **Never `pkill dx`** (or any `pkill -f` pattern that matches other sessions): it kills Daniel's desktop dev server. Stop your server with `serve.sh stop`; it tracks the PID.
- **Never commit `.secrets/`.** Never use a bare `git stash`: the stack is shared across worktrees. Use a WIP commit, or a stash with a unique message applied by SHA.
- **Before a fast-forward or merge, check the incoming paths against ignored files in the way.** A checkout once replaced the ignored `.secrets/` with a tracked link (P-163).
- **Pushing tags or contributor branches** to `MathStruct/Moonkale` needs Daniel's go-ahead. Push over https (`https://github.com/MathStruct/Moonkale.git`); there is no ssh agent.
- **The graph engine's wasm is committed** (`packages/graph-assets/assets/graph_render*`). After changing `packages/graph-render`, rebuild it with `bash packages/graph-render/build.sh` and commit the output.
- **The library crates are versioned by tag** (`ext-api-YYYY-MM-DD`, see `packages/ext-api/CHANGELOG.md`). A change that can break a caller gets a CHANGELOG entry, and the next tag carries it. `MathStruct/moonkale-julia` (Lux, ModelingToolkit and RxInfer flow libraries) depends on such a tag. Moonkale pulls it behind the `julia` feature, by its own tag. While developing both, use uncommitted `[patch]` sections.
- **Driving the desktop app:** use your worktree's own headless display (`tools/headless.sh start|run|click|type|key|shot|stop`, see `markdown/testing/How to Write Tests.md` §7) instead of Daniel's screen, and `stop` it when done.
- **UI strings** live in each crate's `locales/{en,de,zh-CN}.ftl`. Daniel reads German and some Chinese.
- **Security rules for every change** are at the end of `markdown/architecture/Security.md`: the server decides, no secret values anywhere, content is data, bounded parsers, safe connections, audited dependencies, and the page kept current. Apply them in review.
- **Keep docs in step:** the feature's page, `Status.md`, and `markdown/extensions/Extension Catalogue.md` whenever an extension is added, removed or moved.

For Dioxus work read `AGENT-DIOXUS.md` first.

## Sophia (`sophia/`)

Sophia — the content-addressed code store, Datalog query engine, and `sophialang` — now lives directly inside this repository under `sophia/`:

- `sophia/crates/*` (`sophia-hash`, `sophialang-core`, `sophialang-syntax`, `sophia-store`, `sophia-interface`, `sophia-query`, `sophia-ingest`, `sophia-mcp`, `sophia-bench`, `sophia-cli`) are members of the root Cargo workspace, linked by path (no cross-repo git pins).
- `sophia/vault/` holds Sophia's specifications, decisions, research, and backlog (`sophia/vault/Sophia Status.md`, `sophia/vault/Backlog/Sophia Backlog.md`), published together with `markdown/` in the shared Quartz site (`site/build.sh`).
- `sophia/experiments/` holds standalone Julia/Lean measurement scripts; `nix develop ./sophia` (or `./sophia#lean`) provides Julia 1.12/1.13, `metamath`, and `elan`.
- Read `sophia/AGENTS.md` before changing files under `sophia/`.
