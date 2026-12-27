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

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2026-12-27.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `WP-` rows are in the section notes below, `B-` rows in [[Sophia Backlog]].

**Ready.** These touch different files, so they can run at the same time. The Lenticulum library (WP-09a to WP-09d) is parked until Daniel has created the tags ([[Backlog Deferred]]).

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | B-082 | The ids in a stored query's answer are described by kind and label only, in one read of the store (pull request 130, in work) | `sophia-interface`, `sophia-mcp` | S | haiku 1 |
| 2 | B-130c, or the part of B-123 below the syntax | The type checker looks inside a constant or a function in a type; or generic functions and methods without their text, which waits for Daniel's choice ([[Generic Functions and Structs]] §2). The session says which helps the language more | `sophialang-check`; `sophialang-core` | S, M | sophia |
| 3 | B-133, then B-118 | `count(*)` and the step budget of SQL queries behave as in the native executor. Then the ladder to Lenticulum: what keeps each definition of `LenticulumCore` from being lowered | `sophia-query`, `sophia-store`; `sophia-ingest` | S, M | helper 3 |
| 4 | B-042 | An `Index` type, so that an index is shown right in the Julia and the Rust profile. A design first; no existing content id changes | `sophia/lang`, `sophialang-syntax` | M | helper 2 |
| 5 | WP-19 | Annotations with their provenance as layers of the graph, proof annotations included. The nodes say who checked what (slice 1, built); left are the layers, their switches and the list on a definition | the graph view | M | helper 4 |

**Next, when what they wait for is merged:**

- after the rest of B-123: B-131 (generic calls in the interpreter, milestone M4; dispatch as facts is built, B-039).
- ready when a session is free: B-113 (the meaning of every primitive, compared with real Julia).

## Sections

| Note | What |
|---|---|
| [[Backlog Flow and Julia]] | the flow editor, live runs, the Lenticulum library: what Lenticulum waits for; it comes first |
| [[Backlog Code Graph]] | the code graph, annotations, queries, and Sophia as its store ([[North Star]]) |
| [[Backlog Code Editor]] | the code editor and math |
| [[Backlog Collaboration]] | people, agents, comments, version control |
| [[Backlog Platform]] | security, projects, publishing, plots, CI and upkeep |
| [[Backlog Website and Reviews]] | what depends on icosahedrite, the engine of the sites: flashcards in Moonkale, notes on the old engine |
| [[Backlog Deferred]] | nobody starts these until Daniel says so: GPU work, a person at a device, tags only Daniel can create, not needed by the organization |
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
  class WP18,WP03,WP09a,WP09b,WP09c,WP09d deferred;
```

## Done

[[Backlog Done 2026-12]], [[Backlog Done 2026-11]], [[Backlog Done 2026-10]].
