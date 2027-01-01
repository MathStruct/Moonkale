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

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2027-01-01.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `WP-` rows are in the section notes below, `B-` rows in [[Sophia Backlog]].

**Being worked on.** These touch different files, so they run at the same time.

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | WP-36 | Math, the rest ([[Math Delimiters and Renderers]] §6): two backslash formulas side by side lock Rich mode (P-250); formulas in index and search; then diagnostics | `packages/math`, `editors/markdown`, the index | M | formula search |
| 2 | WP-38 | RxInfer's generated program sends the messages on the wires and an energy per factor, as Lenticulum's does ([[Julia and Lenticulum]], *WP-38*) | `julia/` | M | RxInfer messages |
| 3 | B-115 | Step 3: subtyping and dispatch in the type checker, and bounds are enforced ([[Abstract Types]]) | the Sophia crates | L | checker subtyping |

**Next, when what they wait for is merged:**

- after 3: `_well_conditioned_cholesky`, the next function of [[The Ladder to Lenticulum]], and more of `std` with generic functions.
- after 2: WP-45, statistical logic programs in the flow model; split it first ([[Backlog Flow and Julia]]). Then subsystems in the Lenticulum generator (WP-38).

**Next for the editor and website (Daniel, 2027-01-01).** Lenticulum.jl comes first. Keep
the model editor and the Sophia and sophialang work that advances compilation of
LenticulumCore above. Take WP-86 next on the website side. After WP-36 frees the index,
use WP-87 to make the editor and graph agree. Then measure lookup (WP-88) and follow one
statement through WP-89 and WP-90. Schedule those index changes in turn. No active session
changes hands. See [[Backlog Website and Reviews]] for the example and the checks.

## Sections

| Note | What |
|---|---|
| [[Backlog Flow and Julia]] | the flow editor, live runs, the Lenticulum library: what Lenticulum waits for; it comes first |
| [[Backlog Code Graph]] | the code graph, annotations, queries, and Sophia as its store ([[North Star]]) |
| [[Backlog Code Editor]] | the code editor and math |
| [[Backlog Collaboration]] | people, agents, comments, version control |
| [[Backlog Platform]] | security, projects, publishing, plots, CI and upkeep |
| [[Backlog Website and Reviews]] | agreement with Icosahedrite, published references, runs, Lean examples and flashcards |
| [[Backlog Deferred]] | nobody starts these until Daniel says so: GPU work, a person at a device, not needed by the organization |
| [[Sophia Backlog]] | Sophia and sophialang, Moonkale's backend, with section notes of its own |

## What depends on what

The open rows that need another open row. A dotted line means "goes better after". Rows not drawn need nothing open. Yellow rows are deferred.

```mermaid
graph LR
  WP38[WP-38 live runs,<br/>the rest] --> WP39[WP-39 debugger]
  WP19[WP-19 annotations<br/>layer] --> WP30[WP-30 rendering<br/>settings]
  WP18[WP-18 Unison source] --> WP30
  WP19 -.-> WP50[WP-50 comments]
  WP48[WP-48 participants<br/>and roles] --> WP72[WP-72 shared<br/>keyboard]
  WP03[WP-03 Rust editor<br/>as default] --> WP43[WP-43 multibuffers]
  classDef deferred fill:#f3d36b,color:#222;
  class WP18,WP03 deferred;
```

### Knowledge and code

The arrows here are prerequisites. WP-88 and WP-89 can be tested independently after WP-87.
WP-25 already covers projects. WP-43 in [[Backlog Code Editor]] covers editing query results.

```mermaid
graph TD
  WP86[WP-86 Shared examples] --> WP87[WP-87 Link resolution]
  WP87 --> WP88[WP-88 Batch lookup]
  WP87 --> WP89[WP-89 Statements]
  WP89 --> WP90[WP-90 Typed links]
  WP89 --> WP95[WP-95 Notation]
  WP36[WP-36 Math] --> WP95
  WP90 --> WP91[WP-91 Published links]
  WP25[WP-25 Projects] --> WP91
  WP90 --> WP92[WP-92 Evidence]
  WP90 --> WP93[WP-93 Impact]
  WP90 --> WP94[WP-94 Coverage]
  WP92 --> WP96[WP-96 Publish runs]
  WP92 --> WP97[WP-97 Lean examples]
```

## Done

[[Backlog Done 2026-12]], [[Backlog Done 2026-11]], [[Backlog Done 2026-10]].
