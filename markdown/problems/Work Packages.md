---
title: "Work Packages"
description: "The rules that keep parallel branches mergeable: one task per session, the hot spots and their owners, the reserved ADR and P- numbers, and what only Daniel decides. The packages are in Backlog."
tags: [planning, agents, moc]
---
The [[Roadmap]] is the order and [[Status]] is where things stand. The aim of these rules is that several sessions work at once with little waiting: on each other's branches, on the same hot file, or on a decision only Daniel can make.

The packages themselves are in the notes of [[Backlog]], with the queue of what comes next. This page keeps the rules.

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
   | ADR | ADR-0040 | ADR-0039 Claude (`moonkale-julia` lives in this repository, reserved), ADR-0038 Claude (one Datalog engine for Sophia and for graph sources, WP-20, accepted), ADR-0037 Claude (runs are recorded by an extension, WP-38, accepted), ADR-0036 Claude (a run is found in a terminal, WP-38, accepted), ADR-0035 Claude (what a running model sends, WP-38, accepted), ADR-0034 Claude (run records, WP-38, accepted), ADR-0033 Claude (published cards are rebuilt before they are shown, WP-81, accepted), ADR-0032 Claude (plates and typed spaces in the flow model, proposed), ADR-0031 Claude (where annotations live: Sophia annotations in store-truth folders, the jsonl elsewhere, accepted), ADR-0030 Claude (where the truth lives: legacy folders keep files, everything else Sophia, accepted), ADR-0029 Claude (Sophia stores the code graph, accepted), ADR-0028 Claude (files or the graph, accepted: B), ADR-0023 codex (native editor frame measurements, merged), ADR-0024 Claude (block symbols, done), ADR-0025 Claude (sessions, accepted), ADR-0026 Claude (memory and the store, accepted), ADR-0027 Claude (simple by default, accepted) |
   | S-ADR | S-ADR-0014 | S-ADR-0013 Claude (sophialang source lives in files until the store takes over, B-119, SR-163, accepted) |
   | WP | WP-98 | WP-86 to WP-97 Codex ([[Backlog Website and Reviews]], [[Backlog Code Graph]], [[Backlog Code Editor]]), WP-85 Claude ([[Backlog Code Graph]]) |
   | P- | P-251 | P-250 Claude (two adjacent backslash formulas lock Rich mode, WP-36, open); P-249 Claude (the rich Markdown editor drops the backslashes of `\(` and `\[`, WP-36); P-248 Claude (the first click after a new panel closed the wrong one); P-247 Claude (a watcher test hung on Windows); P-246 Claude (plates and typed spaces review findings, WP-37); P-245 Claude (factor subsystem review findings, WP-08); P-244 Claude (live plot review findings: load race, data epochs for stores, WP-40); P-243 Claude (plot step 2 review findings: spec source through a link, SQL aggregate fixes, WP-40); P-242 codex (sharing announcement test outruns remote position at 6× CPU); P-241 codex (standalone fuzz target directory collides with native graph artifacts, procedure corrected); P-240 codex (flow codegen swallowed per-operation write refusals, WP-49 audit); P-239 codex (empty staged diff tab and status refresh race, NEXT-41); P-238 codex (Sophia patches need the fetched rendering, SR-150); P-237 codex (literal pathspecs break stash cleanup, WP-52); P-236 codex (overview dirty-close confirmation focus, WP-26/60); P-235 codex (focus restoration needs the retained panel, WP-64); P-234 codex (guarded futures overflow the wasm stack, WP-57); P-233 Claude (structural edits need index nodes in the Sophia graph); P-232 codex (Sophia All(1000) namespace scan profile, upstream request); P-231 codex (Sophia replay generic memberships, resolved upstream in v0.1.1); P-230 Claude (macOS watch tests see the fixture's own writes); P-229 codex (Sophia full graph traversal worker stack exhaustion; coarse metadata path fixed, upstream traversal open); P-228 codex (pulse browser measurement wrap aliasing, resolved); P-227 codex (flow codegen overwrite content version, resolved); P-225 codex (native FPS recorder idle/input accounting), P-226 codex (real-desktop undo: keyboard layout, resolved); P-222–P-224 Claude (desktop graph blank on WebKitGTK 2.54; panning far out moves nodes; 100k first render 15 s); P-221 Claude (release web client vs Rust 1.99 strip); P-220 Claude (flaky graph-rename diagnostic wait); P-217–P-219 Claude (Windows findings: tab after minimise, Rich relative images, CodeMirror find bar); P-216 Claude (graph surface over the texture limit); P-215 Claude (overlays outside the workbench variables); P-214 Claude (Windows window placement in the work area); P-213 Claude (Windows source builds need LLVM for RocksDB's bindgen); P-212 Claude and codex (pulldown-cmark offset panic); P-211 codex (preview row queries and folding repeated full text work, WP-69); P-210 codex (complete multi-document rename and coordinated history); P-209 codex (bounded CI startup recovery and diagnostics); P-208 codex (graph rename refuses multi-file subsets); P-207 codex (CodeMirror external UTF-16 boundaries); P-206 codex (save completion must acknowledge submitted text); P-205 codex (graph structural preview freshness); P-204 codex (revision-aware structural proposals); P-203 codex (nested browser fixture workspace); P-202 codex (WP-67 lossless patch foundation); P-200 codex (WP-66 experimental v1 committed c564f15c); P-201 Claude (workspace-settings writes overlapped); P-199 codex (Ladybug prebuilt metadata in a read-only registry, NEXT-5); P-198 codex (Rust editor accessibility/backend activation, committed 80d4cb96); P-186–P-194, P-196 (editor frames) and P-197 (documentation previews) are codex's, merged 2026-10-15; P-195 is whole-drive watching (Claude) |

4. **Done means mergeable:**
   - the gates (fmt, layering, colours, strings, tests, clippy, docs, wasm check);
   - the package's own browser suites, plus the suites of every crate it touched;
   - the docs it changes (the feature's page, [[Status]], [[Extension Catalogue]] when an extension changes);
   - a pull request that says what was verified, what was skipped and what is open.

   The orchestrator merges it. No review by a second agent is needed for now.
5. **No idle waiting.** A blocked task says in its pull request what blocks it, and the session finishes the rest of it.
6. **Merge often, small.** A package that runs longer than about three sessions is split. `dev` moves daily, and each branch merges it before its pull request is opened.

## What only Daniel decides

Only fundamental decisions ([[Running Several Agents]], "Decisions while agents run"); the coordinator decides the rest. Batched, not blocking. Each package keeps working on its other parts until the answer arrives.

**Open fundamental questions:** none at the moment.

**Decided by the coordinator (2026-10-14), formerly listed here:**
- **The second wave's order:** WP-46 sessions, then WP-50 comments, then WP-55 benchmarks, then WP-40 plots, WP-13 pushdown, and WP-37 plates once WP-08 lands. Sessions come first because comments, run records and the memory decision all key by session.
- **WP-14's writes go through the policy gate,** like agent writes: the gate classifies every write, a person's own edit is allowed without a prompt, and an agent's is a proposal (SW-23). One mechanism, not two.
- **WP-18's fixture:** a small Unison codebase created in the test from scratch (a handful of definitions, one rename, one dependency chain), not a downloaded one, so the test is hermetic.
- **WP-12:** the Supabase study's rejections become final through review by the coordinator, under the [[Scrutiny]] test. Daniel can always overturn an entry.
