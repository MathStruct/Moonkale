---
title: "Backlog"
description: "What Moonkale should get next, in one list: how a task is written, picked and closed, the queue the orchestrator keeps, the sections with their open rows, and what depends on what. Built like Lenticulum's Feature Backlog and Sophia's backlog."
tags: [planning, agents, moc]
---
The tasks of Moonkale. Each section has a note with its open rows; this page holds the conventions, the queue, and the dependency graph. It is built like Lenticulum's *Feature Backlog* and Sophia's [[Sophia Backlog]], so a session finds its way in all three.

## Conventions

**Rows.** `| id | task | status | needs | size | priority | source | touches | done when |`

- **id:** `WP-NN`, stable and never reused. The next free number is in the reservation table of [[Work Packages]]. Sophia's rows are `B-NNN`.
- **status:** *planned* (specified or asked for, not started), *proposed* (an idea with a reason, not yet accepted by Daniel), *partial* (the row says only what is left; what is done stands in the done note).
- **needs:** the rows that must be done first. A row that only goes better after another says so in its text. A row with `—` can start now.
- **size:** **S** about one session, **M** two to four, **L** many (split before starting).
- **priority:** **high** (a project of the organization waits for it, or it limits something now), **medium**, **low**. A proposal of the orchestrator until Daniel sets it.
- **source:** where it was asked for: a specification, a decision, a problem, an issue, or Daniel with the date.
- **touches:** the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

**Adding.** A request from Daniel, a problem or an audit that asks for work gets a row in the note it belongs to.

**Closing.** The pull request that finishes a task removes its row and writes it, with its id, at the top of the month's done note: the date, the commit, and what was verified and how. When a part is finished, the done note gets that part and the row keeps the rest. The orchestrator merges, updates the queue and the graph, and writes the "Next session" section of [[Status]]. One task per session (`AGENTS.md`, *How the sessions work together*).

## The queue

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2026-12-28.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `WP-` rows are in the section notes below, `B-` rows in [[Sophia Backlog]].

**Being worked on.** These touch different files, so they run at the same time.

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | WP-09a, WP-09b | Edge directions and the Lenticulum library in one pull request. The Julia libraries are in `julia/` since 2026-12-28 ([[ADR-0039 moonkale-julia lives in this repository again]]), so no tag is needed. Then WP-09c and WP-09d in a session of their own | `julia/`, the flow model and editor | L | helper 1 |
| 2 | WP-36 | Math in Markdown ([[Math Delimiters and Renderers]]). The parser and the choice of LaTeX or Typst are built. Left: the rich editor keeps every delimiter form when it saves (P-249), then renders with both | `packages/js/milkdown`, `editors/markdown` | M | math |
| 3 | WP-20 | Datalog over graph sources with Sophia's engine ([[ADR-0038 One Datalog engine for Sophia and the graph]]). The engine is a crate of its own; next the graph's facts, then the dialect in the query panel | `sophia-datalog`, a new `graph-query` | M | graph queries |
| 4 | Arrays | An array value with `length` and `getindex`, the next rung of [[The Ladder to Lenticulum]]; a design first. The primitives run (`log`, `sqrt`) | `sophialang-eval`, `sophialang-syntax` | L | arrays |
| 5 | B-115 | Abstract types, in the order of [[Abstract Types]] §8; the core first. The dispatch rule with parents and bounds is built; next, how a definition names its parent | `sophialang-core` | L | sophia |
| 6 | B-123 step d | Methods of `+` and other built-ins with a type of the tree ([[Generic Functions and Structs]] §5.6) | `sophialang-syntax`, `sophia-interface`, `sophia-build` | M | operators |

**Next, when what they wait for is merged:**

- after 6: `std` with generic functions, the rest of B-123.
- after 5, step 2: type parameters of a `struct` (B-126).

## Sections

| Note | What |
|---|---|
| [[Backlog Flow and Julia]] | the flow editor, live runs, the Lenticulum library: what Lenticulum waits for; it comes first |
| [[Backlog Code Graph]] | the code graph, annotations, queries, and Sophia as its store ([[North Star]]) |
| [[Backlog Code Editor]] | the code editor and math |
| [[Backlog Collaboration]] | people, agents, comments, version control |
| [[Backlog Platform]] | security, projects, publishing, plots, CI and upkeep |
| [[Backlog Website and Reviews]] | what depends on icosahedrite, the engine of the sites: flashcards in Moonkale, notes on the old engine |
| [[Backlog Deferred]] | nobody starts these until Daniel says so: GPU work, a person at a device, not needed by the organization |
| [[Sophia Backlog]] | Sophia and sophialang, Moonkale's backend, with section notes of its own |

## What depends on what

The open rows that need another open row. A dotted line means "goes better after". Rows not drawn need nothing open. Yellow rows are deferred.

```mermaid
graph LR
  WP38[WP-38 live runs,<br/>the rest] --> WP39[WP-39 debugger]
  WP09a[WP-09a edge<br/>directions] --> WP09b[WP-09b Lenticulum<br/>library]
  WP09b --> WP09c[WP-09c end to end<br/>with Julia]
  WP09b --> WP09d[WP-09d a graph<br/>built in Julia]
  WP20[WP-20 Datalog dialect] --> WP45[WP-45 statistical<br/>logic programs]
  WP19[WP-19 annotations<br/>layer] -.-> WP20
  WP19 --> WP30[WP-30 rendering<br/>settings]
  WP18[WP-18 Unison source] --> WP30
  WP19 -.-> WP50[WP-50 comments]
  WP48[WP-48 participants<br/>and roles] --> WP72[WP-72 shared<br/>keyboard]
  WP03[WP-03 Rust editor<br/>as default] --> WP43[WP-43 multibuffers]
  classDef deferred fill:#f3d36b,color:#222;
  class WP18,WP03 deferred;
```

## Done

[[Backlog Done 2026-12]], [[Backlog Done 2026-11]], [[Backlog Done 2026-10]].
