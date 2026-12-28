# AGENTS.md — start here

You are working on **Moonkale**, a graph-native code and knowledge editor in Rust and Dioxus 0.7. It opens folders and database connections, shows everything as one graph, and is driven by extensions. It runs on the desktop (Linux, plus macOS and Windows builds), the web (wasm client + server) and Android. Its long-term target is the [North Star](markdown/architecture/North%20Star.md): code as a graph in a database, Unison-like, where several languages, IRs, e-graphs and type systems live on one graph, proofs are annotations, and the code graph meets a knowledge graph. The near-term driver is the factor-graph editor for Lenticulum.jl ([Julia and Lenticulum](markdown/architecture/Julia%20and%20Lenticulum.md)).

`markdown/` is the design record (an Obsidian vault, published as the website). Read it before changing things; update it when you do.

## Which session are you?

If your first message gives you one task, or your session has the tag `worker`, you are a **worker**: read on here. If Daniel talks to you without such a task, or a scheduled check wakes you, you are the **orchestrator**: read `markdown/Orchestrating.md` from the newest `dev` (`git fetch origin dev && git show origin/dev:markdown/Orchestrating.md`) before anything else, also after a compact or a clear. It holds Daniel's standing instructions; write new ones there in the turn they are given.

## Read first

1. `markdown/Home.md`: the map of the vault.
2. `markdown/Status.md`: what is built. Compare behaviour with accepted requirements before deciding whether to fix the code or the page.
3. `markdown/Backlog/Backlog.md`: the queue, and the open packages in its section notes. `markdown/problems/Work Packages.md` has the hot spots and the reserved ADR and P- numbers. Your task comes from the orchestrator (below).
4. `markdown/architecture/Project Structure.md` and `markdown/Development.md`: crates, building, running.
5. `markdown/testing/How to Write Tests.md`, `packages/web/tests/e2e/README.md`: unit tests and the browser suites.
6. `markdown/specifications/README.md`: Daniel's small numbered specs, and the planned, unnumbered ones.
7. The ADRs in `markdown/decisions/`: the decisions that hold. Don't relitigate an accepted one without a new ADR.

## How the sessions work together

Since 2026-12-26 all agents are Claude sessions in the cloud: one **orchestrator** and several **workers**. Each has its own container and clone, so ports, target dirs and worktrees don't collide. Older pages that speak of Codex, Mistral, agy, worktrees on Daniel's machine or `HANDOFF-…` files describe how it was before.

**Branches.** `master` is the tested state. `dev` is where work comes together. Every session works on its own branch, made from the newest `dev` (the clone starts on `master`, so run `git fetch origin dev` first).

**A worker:**
1. takes the one task the orchestrator gives it. Without one, the first *ready* row of the queue whose files no open pull request touches;
2. works on its own branch, commits early and pushes often: the container goes away;
3. runs the gates below. CI does not run on branches, so what you did not run, nobody ran. The pull request lists what passed and what was skipped, and why;
4. merges the newest `dev` into its branch and opens **one pull request to `dev`**, never to `master`. Its description names the task (`WP-NN`, `B-NNN`, the issue), what is left open, and any question;
5. watches its pull request until it is merged or closed (`subscribe_pr_activity`, right after opening it; no polling): it answers comments, fixes what the orchestrator or a check asks for, and resolves conflicts with `dev`. The merge is the signal for the next task;
6. updates the pages of its feature. It leaves `Status.md` ("Next session"), the queue, the hot-spot table and the number reservations to the orchestrator, and asks it for ADR and P- numbers.

**The orchestrator** gives out tasks whose files don't overlap, reads and merges the pull requests into `dev`, closes the backlog rows, reserves numbers, merges `dev` into `master` when `dev` is in a good state, and repairs `master` first when its CI is red. Merges are **merge commits**, never squashed: CI skips what was already green, which it can only see when the tested commits are contained. It decides everything that isn't fundamental (naming, defaults, order, how a requirement is read, proposed ADRs that refine an accepted direction), records the reason, and tells Daniel in a line. Daniel decides the project's direction and scope, licensing, security posture, reversing an accepted ADR, and anything that costs money or makes a public commitment.

How the orchestrator does this, and what Daniel has decided, is in `markdown/Orchestrating.md`. Daniel talks to the orchestrator only (2026-12-28); workers bring their questions to it.

**No review by a second agent is needed for now**: only Claude is available. When a member of the organization brings in another model for reviews, the rule comes back here.

**Whose pull requests.** The worker sessions' come from the account `fraktalgemuese`, on a `claude/…` branch of this repository. Those of `DanielBoigk` are welcome too (now and then his icosahedrite agent sends one). The orchestrator checks both, asks for corrections where needed, and merges them. All others are closed or left alone for now.

**What not to start.** Tasks that need a person at a desktop, a phone or a Windows machine, and tasks no project of the MathStruct organization needs (more database backends, for example). GPU and graph-rendering work also waits: someone else does it later. They are in `markdown/Backlog/Backlog Deferred.md`.

- **Clean up.** Never build in `/tmp`. Disk is limited; `cargo clean` before it runs out.
- **Numbers.** Problems go into `markdown/problems/Problem Log.md` with `markdown/templates/Problem Template.md`; decisions use `markdown/templates/ADR Template.md`.

## One task per session

One task, one pull request, then a fresh session. The orchestrator starts a session for a task and archives it when its pull request is merged and nothing is left unpushed (Daniel, 2026-12-27). What the next session needs to know belongs in the vault, not in a chat. For read-only requests leave the vault untouched.

## Before you open a pull request: the gates

Keep these local gates. Also inspect `tools/ci-changes.py` and `.github/workflows/ci.yml` for affected jobs including content-ID and dependency audits. For Sophia changes follow `sophia/AGENTS.md` as well. Run at least the checks for the crates you touched and what depends on them; report the skipped ones. A change to documentation only needs the front matter check.

```sh
cargo fmt --all --check
cargo fmt --manifest-path fuzz/Cargo.toml --check   # the fuzz crate is its own workspace
python3 tools/test-ci-changes.py   # the rules that choose CI jobs name every crate they must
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
packages/web/tests/e2e/serve.sh start
packages/web/tests/e2e/run-all.sh <suite> …
packages/web/tests/e2e/serve.sh stop
```

## Rules that have bitten before

- **Never `pkill dx`** (or any `pkill -f` pattern that matches other sessions): it kills Daniel's desktop dev server. Stop your server with `serve.sh stop`; it tracks the PID.
- **Never commit `.secrets/`.** Never use a bare `git stash`: worktrees share the stack. Use a WIP commit.
- **Before a fast-forward or merge, check the incoming paths against ignored files in the way.** A checkout once replaced the ignored `.secrets/` with a tracked link (P-163).
- **Pushing a tag** to `MathStruct/Moonkale` needs Daniel's go-ahead (it starts a release or a library version). Push over https; there is no ssh agent.
- **The graph engine's wasm is committed** (`packages/graph-assets/assets/graph_render*`). After changing `packages/graph-render`, rebuild it with `bash packages/graph-render/build.sh` and commit the output.
- **The library crates are versioned by tag** (`ext-api-YYYY-MM-DD`, see `packages/ext-api/CHANGELOG.md`). A change that can break a caller gets a CHANGELOG entry, and the next tag carries it. The Julia libraries and `Moonkale.jl` are in `julia/` (ADR-0039) and need no tag; keep that folder self-contained, because it may move out again.
- **Driving the desktop app:** use your worktree's own headless display (`tools/headless.sh start|run|click|type|key|shot|stop`, see `markdown/testing/How to Write Tests.md` §7) instead of Daniel's screen, and `stop` it when done.
- **UI strings** live in each crate's `locales/{en,de,zh-CN}.ftl`. Daniel reads German and some Chinese.
- **Security rules for every change** are at the end of `markdown/architecture/Security.md`: the server decides, no secret values anywhere, content is data, bounded parsers, safe connections, audited dependencies, and the page kept current.
- **Keep docs in step:** the feature's page, `Status.md`, and `markdown/extensions/Extension Catalogue.md` whenever an extension is added, removed or moved.

For Dioxus work read `AGENT-DIOXUS.md` first.

## Sophia (`sophia/`)

Sophia — the content-addressed code store, Datalog query engine, and `sophialang` — now lives directly inside this repository under `sophia/`:

- `sophia/crates/*` (`sophia-hash`, `sophialang-core`, `sophialang-syntax`, `sophialang-eval`, `sophialang-check`, `sophia-store`, `sophia-interface`, `sophia-datalog`, `sophia-query`, `sophia-ingest`, `sophia-mcp`, `sophia-bench`, `sophia-build`, `sophia-cli`) are members of the root Cargo workspace, linked by path (no cross-repo git pins).
- `sophia/lang/` is sophialang's own source (`.sph` files and `sophialang.toml`, SPEC-012). `sophia test sophia/lang` runs its tests, `sophia build sophia/lang` makes a store of it; stores are never committed.
- `sophia/vault/` holds Sophia's specifications, decisions, research, and backlog (`sophia/vault/Sophia Status.md`, `sophia/vault/Backlog/Sophia Backlog.md`), published together with `markdown/` in the shared site (`site/build.sh`).
- `sophia/experiments/` holds standalone Julia/Lean measurement scripts; `nix develop ./sophia` (or `./sophia#lean`) provides Julia 1.12/1.13, `metamath`, and `elan`.
- Read `sophia/AGENTS.md` before changing files under `sophia/`.
