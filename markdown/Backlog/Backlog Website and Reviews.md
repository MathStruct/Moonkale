---
title: "Backlog Website and Reviews"
description: "Work packages that share something with icosahedrite, the engine of the MathStruct sites: links between mathematics and code, evidence from runs, publication and flashcards."
tags: [planning, backlog, learning]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

These rows depend on [icosahedrite](https://github.com/MathStruct/Icosahedrite), the engine of the MathStruct sites. Daniel's icosahedrite session does them when Daniel asks for one, or the orchestrator gives them out (Daniel, 2026-12-26). For the priorities of 2027-01-01 see [[Backlog]]. WP-83 can still wait.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-86 | **Compare the editor and the site** on a small Lenticulum example. Keep the inputs and expected targets together | proposed | — | S | high | Daniel, 2027-01-01 (see [[Backlog Website and Reviews]]) | index tests, site test harness | one command compares both outputs to the same expectations, reports the source span of a disagreement and fails on a deliberately changed target |
| WP-91 | **Follow published references** in a project from a pinned, public list of names, ids and URLs. Try a local sample before a site supplies one | proposed | WP-25, WP-90 | M | medium | Daniel, 2027-01-01 (see [[Backlog Website and Reviews]]) | project sources, index | follow a Wiki statement to a Lenticulum proof offline with both snapshots present. A stale or missing target names the site and revision, never a similarly named local page |
| WP-96 | **Publish a recorded run** with the claim it tests. Reuse [[ADR-0034 Run records]] and WP-38 | proposed | WP-92 | M | medium | Daniel, 2027-01-01 (see [[Backlog Website and Reviews]]) | runs extension, site export | a selected failed and successful run export their inputs, seed, environment, revision and figure references where recorded. Flag missing fields. A private path and a secret in the fixture stay out |
| WP-97 | **Inspect a Lean example** with the output and checker information saved by its project | proposed | WP-92 | M | low | Daniel, 2027-01-01 (see [[Backlog Website and Reviews]]) | Markdown, evidence view | show the type or goals from a matching record. Changing imports or toolchain marks it stale. Opening a vault runs no code |
| WP-83 | **Reviews, the rest of WP-81** ([[ADR-0033 Published cards are rebuilt before they are shown]]). In this order: decks from the notes of an open vault, not only from published sites; the history kept in step between devices without a file. Program cards stay out until Daniel decides: their frame would run in a window that can write files (Q-ADR-0018 of icosahedrite) | planned | — | M each | low | what WP-81 left open; Daniel's icosahedrite session, 2026-12-26 | `extensions/review`, `services/learning` | a card written in an open note is asked the same day, with the same dates as in the learning app |

**The engine's version.** `site/build.sh` names the commit of the engine the site is built with. A newer one is taken by changing that line. Before: build with both (`ICOSAHEDRITE_DIR=<checkout> site/build.sh`), and compare with `tools/parity.ts compare` of the engine's repository; no page and no link may be lost.

## From a Lenticulum result to its evidence

Daniel, 2027-01-01. The first use is to edit a result in Lenticulum.jl and follow it to the same
proof and implementation in Moonkale and on the published site. This gives Sophia's SR-20 and
B-056 ([[Backlog Long-term]]) a first test. [Icosahedrite PR #64](https://github.com/MathStruct/Icosahedrite/pull/64)
proposes the publisher's side. Its proposals are not prerequisites for starting here.

**First comparison (WP-86).** Take a small example from the adjoint notes. Put two statements
on one page, a formalization table naming Lean's `hasFDerivAt_loss` for one of them, a Julia
definition and a link back. Keep the difference in assumptions. Include an alias, a missing
anchor and two notes with the same name. Start with what both tools resolve today. Compare
the target of each occurrence against a hand-written answer, independent of labels, graph
layout and array positions. Record unsupported cases explicitly and turn them into required
checks as WP-87, WP-89 and WP-90 land. Include a negative test so agreement on a wrong target
cannot pass. Run against the pinned engine locally. A normal edit must work offline.

**Why start with links?** In `packages/ext-api/src/wiki.rs`, `resolve_in` prefers the same
directory. In `packages/services/index/src/graph.rs`, `file_by_stem` takes the shortest path.
Try linking from `Algebra/Theorem.md` to Definition with both `Definition.md` and
`Algebra/Definition.md` present. The editor keeps a heading but the index's
`extract/wikilinks.rs` drops it before deduplicating. Test a same-page reference too.
Keep Obsidian conventions for ordinary folders where intended. Compare the shared subset
for published projects and report an unsupported or ambiguous reference at its source.

**What changes?** Distinguish the logical statement, its revision, its content and its location.
A move changes the location. A stronger assumption changes the revision. Identical text alone
does not identify two claims. Keep the source of each assertion and distinguish it from a
suggestion by a tool. Follow [[ADR-0030 Where the truth lives]] and
[[ADR-0031 Where annotations live]]. Use the existing query engine
([[ADR-0038 One Datalog engine for Sophia and the graph]]) for views of the same records.

**Cost to check.** For WP-88 compare the current resolver with the batch on the same local
and remote fixture. Record cold and warm p50 and p95, bytes transferred, requests, peak
memory and work after a one-line edit. Include an edit with no links. WP-55 can collect these
results later. Measure repeated previews separately from lookup. The comparison and export
run outside the editor's typing path. The static page should need only links to the evidence
the author selected. Keep run traces, manifests and any licensed dataset export separate.
