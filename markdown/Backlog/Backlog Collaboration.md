---
title: "Backlog Collaboration"
description: "Open work packages: People, agents, comments and version control."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 50 | **Comments** ([[Annotations]] steps + SW-30, 31, 34): threads on text, nodes, flow blocks, cells; rich rendering; `@agent` mentions later | `moonkale-core` (Annotation kind), ext-api, editors, the state store | — | M | a comment on a flow block and one on a table cell, both found in the Annotations panel |
| 49 | **Proposals and optimistic writes, the rest** (SW-20, 21, 23; text and SQL row proposals are built, [[Shared Work]]): current author and time on a proposal, a durable inbox for several agents | `moonkale-core` ★, `sources/*`, the review view | — | M | a proposal shows who made it and when, and the inbox survives a restart |
| 48 | **Participants, roles and agent tasks** ([[Shared Work]] SW-01 to 08): roles per session, agents with sponsors, a task queue, an approval inbox, attribution, budgets | server (accounts first), shell, `editors/agent`, the entity log | accounts on the server; 46 | L (split) | two people and an agent in one session, the agent's writes approved from the inbox |
| 72 | **Keyboard sharing** (AU-12; cursor and pointer sharing, follow and Stop are built, [[Collaboration]]) | presence (server hub), shell, editors | accounts (SW-02) | M | a grant is given, visible, and taken back |
| 53 | **A version-control trait, semantic diffs, then Jujutsu** (VC-20, 21, 23): history of a node; flow and table diffs; jj as the second system | `moonkale-core` ★ (the trait), `extensions/git`, `editors/flow`, `editors/table` | 51 | L | a flow diff drawn on the canvas; the same views on a jj repository |
