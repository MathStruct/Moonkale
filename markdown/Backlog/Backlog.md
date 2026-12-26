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

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2026-12-26.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `WP-` rows are in the section notes below, `B-` rows in [[Sophia Backlog]].

**Ready.** These touch different files, so they can run at the same time.

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | WP-38, part 5 | A recorded run shown on its flow, and two runs side by side (LT-13). Read [[Lenticulum Frontend Requirements]], [[ADR-0034 Run records]], [[ADR-0036 A run is found in a terminal]], [[ADR-0037 Runs are recorded by an extension]] | `editors/flow`, `extensions/runs`, `services/live` | M | helper 1 |
| 2 | B-110, then B-120 | The printer checks its own output (the check in `sophialang-syntax`; its call in `export` after B-105). Then `sophia build`: a store built from `.sph` files ([[SPEC-012 Sophialang Source Files]], accepted by Daniel 2026-12-26). One pull request each | `sophialang-syntax`, `sophia-cli` | S, M | sophia |
| 3 | B-105 with B-103 | The missing edges and the nominal-kind bugs of Moonkale's interface. Issues 35, 37 and 54 | `sophia-interface` | M | — |
| 4 | B-104 with B-106 | Checks over a whole component; the backends agree. Issues 26, 32, 33 and 34 | `sophia-hash`, `sophia-store` | M | helper 2 |
| 5 | WP-27 with WP-23 and B-109 | [[Status]] checked against the code; what is left of issues 15, 20 and 45, and close what is done | docs, `Cargo.toml` (`rust-version`) | S | helper 3 |

**Next, when what they wait for is merged:**

- after 1: WP-10 (run a model from the editor), then WP-09 (the Lenticulum library; split it first);
- after 2: B-121 (the sample and a first `std` as `.sph` files in `sophia/lang/`); B-041 (comments inside a definition), which writing files back needs; B-123 (text for structs and methods); B-042 (an `Index` type);
- after 3: B-060 with B-098 (a text save is one transaction);
- after 4: B-099 (`run_sql` honours the deadline), then B-108 (ingestion and experiment scripts, issues 42 and 44);
- then B-039 and B-038 (dispatch and the interpreter, milestone M4), WP-19 (annotations as layers).

## Sections

| Note | What |
|---|---|
| [[Backlog Flow and Julia]] | the flow editor, live runs, the Lenticulum library: what Lenticulum waits for; it comes first |
| [[Backlog Code Graph]] | the code graph, annotations, queries, and Sophia as its store ([[North Star]]) |
| [[Backlog Code Editor]] | the code editor and math |
| [[Backlog Collaboration]] | people, agents, comments, version control |
| [[Backlog Platform]] | security, projects, publishing, plots, CI and upkeep |
| [[Backlog Website and Reviews]] | What depends on icosahedrite, the engine of the sites: flashcards in Moonkale, notes on the old engine | 2 |
| [[Backlog Deferred]] | nobody starts these until Daniel says so: GPU work, a person at a device, not needed by the organization |
| [[Sophia Backlog]] | Sophia and sophialang, Moonkale's backend, with section notes of its own |

## What depends on what

The open rows that need another open row. A dotted line means "goes better after". Rows not drawn need nothing open. Yellow rows are deferred.

```mermaid
graph LR
  WP38[WP-38 live runs] --> WP10[WP-10 run a model<br/>from the editor]
  WP38 --> WP39[WP-39 debugger]
  WP10 -.-> WP09[WP-09 Lenticulum<br/>library]
  WP20[WP-20 Datalog dialect] --> WP45[WP-45 statistical<br/>logic programs]
  WP19[WP-19 annotations<br/>layer] -.-> WP20
  WP19 --> WP30[WP-30 rendering<br/>settings]
  WP18[WP-18 Unison source] --> WP30
  WP19 -.-> WP50[WP-50 comments]
  WP21[WP-21 index in a<br/>Sophia store] -.-> WP54[WP-54 tools<br/>as actors]
  WP48[WP-48 participants<br/>and roles] --> WP72[WP-72 shared<br/>keyboard]
  WP03[WP-03 Rust editor<br/>as default] --> WP43[WP-43 multibuffers]
  B105 -.-> B110[B-110 printer<br/>checks itself]
  B120[B-120 sophia build<br/>from .sph files] --> B121[B-121 sample and std<br/>as .sph files]
  B120 --> B122[B-122 freeze<br/>the ids]
  B105[B-105 interface<br/>edges] -.-> B060[B-060 accept a text<br/>in one transaction]
  B060 --> B098[B-098 write_text in<br/>one transaction]
  B104[B-104 component<br/>checks] -.-> B099[B-099 deadline<br/>in run_sql]
  classDef deferred fill:#f3d36b,color:#222;
  class WP18,WP03 deferred;
```

## Done

[[Backlog Done 2026-12]], [[Backlog Done 2026-11]], [[Backlog Done 2026-10]].
