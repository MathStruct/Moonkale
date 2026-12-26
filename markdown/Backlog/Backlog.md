---
title: "Backlog"
description: Where the open tasks are, how a task is picked and closed, and where finished tasks go. One task per agent session; the handoff to the next session is the top section of Status.
tags: [planning, agents, moc]
---
**Open tasks** are in the section notes below, one row each, and Sophia's in [[Sophia Backlog]]. The *queue* says what comes next. A request from Daniel, a problem or an audit that asks for new work gets a row in the note it belongs to, with a number from the reservation table in [[Work Packages]].

**Finished tasks** move from their section note to this folder's `Backlog Done <yyyy-mm>.md` (one note per month, newest at the top), with the date, the commit and one line on what was verified and how.

**One task per session.** When a task is finished:

1. its gates pass and its pull request to `dev` is open, as `AGENTS.md` describes. The pull request moves the row to the month's done note;
2. the orchestrator merges it, updates the queue, and overwrites the "Next session" section of [[Status]] when it merges `dev` into `master`. History belongs in the done note, not there.

**Several sessions.** The orchestrator gives out the tasks and merges the pull requests (`AGENTS.md`, *How the sessions work together*).

## The queue

*Kept by the orchestrator (`AGENTS.md`, *How the sessions work together*). Last changed 2026-12-26.* The order follows what the projects of the MathStruct organization need: Lenticulum's model editor, and Sophia with sophialang as Moonkale's backend and the store of a new language. `WP-` rows are in the section notes below, `B-` rows in [[Sophia Backlog]].

**Ready.** These touch different files, so they can run at the same time.

| # | Task | What to do | Touches | Size | Session |
|---|---|---|---|---|---|
| 1 | WP-38, part 5 | A recorded run shown on its flow, and two runs side by side (LT-13). Read [[Lenticulum Frontend Requirements]], [[ADR-0034 Run records]], [[ADR-0036 A run is found in a terminal]], [[ADR-0037 Runs are recorded by an extension]] | `editors/flow`, `extensions/runs`, `services/live` | M | helper 1 |
| 2 | B-097 with B-101 | sophialang prints and parses back without a changed id; `##` comments. Issues 27 to 31 and 52 | `sophialang-syntax` | M | sophia |
| 3 | B-105 with B-103 | The missing edges and the nominal-kind bugs of Moonkale's interface. Issues 35, 37 and 54 | `sophia-interface` | M | — |
| 4 | B-104 with B-106 | Checks over a whole component; the backends agree. Issues 26, 32, 33 and 34 | `sophia-hash`, `sophia-store` | M | — |
| 5 | B-107 | The query worker, the MCP server, the CLI and the benchmarks. Issues 40 and 41 | `sophia-query/src/bounded.rs`, `sophia-mcp`, `sophia-cli`, `sophia-bench` | M | helper 2 |
| 6 | WP-27 with WP-23 and B-109 | [[Status]] checked against the code; what is left of issues 15, 20 and 45, and close what is done | docs, `Cargo.toml` (`rust-version`) | S | helper 3 |

**Next, when what they wait for is merged:**

- after 1: WP-10 (run a model from the editor), then WP-09 (the Lenticulum library; split it first);
- after 2: B-041 (comments inside a definition), then B-042 (an `Index` type);
- after 3: B-060 with B-098 (a text save is one transaction);
- after 4: B-099 (`run_sql` honours the deadline), then B-108 (ingestion and experiment scripts, issues 42 and 44);
- then B-039 and B-038 (dispatch and the interpreter, milestone M4), WP-19 (annotations as layers).

## Open

| Note | Section | Open rows |
|---|---|---|
| [[Backlog Flow and Julia]] | The flow editor, live runs and Lenticulum: the near-term driver | 5 |
| [[Backlog Code Graph]] | The code graph and Sophia as its store ([[North Star]]) | 10 |
| [[Backlog Code Editor]] | The code editor and math | 2 |
| [[Backlog Collaboration]] | People, agents, comments and version control | 6 |
| [[Backlog Platform]] | Security, projects, publishing, CI and upkeep | 7 |
| [[Backlog Deferred]] | Nobody starts these: GPU work, a person at a device, not needed by the organization | 21 |
| [[Sophia Backlog]] | Sophia and sophialang, with its own section notes | see there |

## Done

[[Backlog Done 2026-12]], [[Backlog Done 2026-11]], [[Backlog Done 2026-10]].
