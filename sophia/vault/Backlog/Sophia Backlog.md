#overview #planning

> The open tasks of Sophia, one note per section in this folder (indexed below), how a task is picked and closed, and where finished tasks go. One task per agent session; the handoff to the next session is the top section of [[Sophia Status]].

> Sources: original to this repository; [[Milestones]], [[Sophia Status]].

**Rows.** `| id | task | status | needs | size | source | done when |`. Status: *planned* (specified or asked for), *proposed* (an idea with a reason, not yet accepted by Daniel), *partial*, *done*. Size: **S** about one session, **M** two to four, **L** many (split before starting). Ids are `B-nnn`, never reused. Priorities are proposals until Daniel sets them.

**Picking a task.** Take the task the orchestrator gives you (the queue is at the top of [[Work Packages]]); otherwise the first *planned* row, in the order of the section notes below, whose needs are done. A specification, requirement (SR-nn), problem (SP-nnn) or review that asks for work gets a row in the section note it belongs to.

**Closing a task.** Its gates pass, and its pull request to `dev` moves the row to `Sophia Backlog Done <yyyy-mm>.md` in this folder (one note per month) with the date, the commit and what was verified and how.

**Several sessions.** The orchestrator gives out the tasks and merges the pull requests (`AGENTS.md`, *How the sessions work together*).

## Open

The order below is a proposal (2026-11-17, B-001), following SR-125 (Moonkale first) and the order of [[Milestones]]; Daniel sets the priorities. Rows marked *proposed* wait for his decision before work starts. The sections follow that order, one note each in this folder; a new row goes into the note it belongs to.

| note | section | open rows |
|---|---|---|
| [[Backlog Moonkale]] | Moonkale and the folder store (SR-125) | 6 |
| [[Backlog Fable Review]] | Open findings of Fable's review | 5 |
| [[Backlog Query Engine]] | Query engine and agents | 10 |
| [[Backlog Semantic Experiments]] | Semantic boundary experiments ([[Semantic Boundary Experiments]], SR-124, SR-139) | 13 |
| [[Backlog Storage]] | Storage (measure first, layout changes need Daniel, SR-126) | 3 |
| [[Backlog Sophialang]] | Language: sophialang (M4 to M6, SR-154) | 18 |
| [[Backlog Store Semantics]] | Store semantics, later | 8 |
| [[Backlog Vault]] | Vault and documentation | 3 |
| [[Backlog Long-term]] | Long-term directions (not planned; listed so they have a row) | 6 |
