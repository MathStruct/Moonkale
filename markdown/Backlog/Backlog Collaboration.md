---
title: "Backlog Collaboration"
description: "Open work packages: People, agents, comments and version control."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-50 | **Comments:** threads on text, nodes, flow blocks and cells, rich rendering; `@agent` mentions later | planned | — | M | medium | [[Annotations]]; SW-30, 31, 34 ([[Shared Work]]) | `moonkale-core` (Annotation kind), ext-api, editors, the state store | a comment on a flow block and one on a table cell, both found in the Annotations panel |
| WP-49 | **Proposals, the rest:** current author and time on a proposal, a durable inbox for several agents | partial | — | M | medium | SW-20, 21, 23 ([[Shared Work]]) | `moonkale-core` ★, `sources/*`, the review view | a proposal shows who made it and when, and the inbox survives a restart |
| WP-48 | **Participants, roles and agent tasks:** roles per session, agents with sponsors, a task queue, an approval inbox, attribution, budgets. Accounts on the server come first | planned | — | L (split) | low | SW-01 to 08 ([[Shared Work]]) | server, shell, `editors/agent`, the entity log | two people and an agent in one session, the agent's writes approved from the inbox |
| WP-72 | **Keyboard sharing** with a grant; needs the accounts of WP-48 | partial | WP-48 | M | low | AU-12 ([[Agents in the UI and on the Graph]]; Daniel, 2026-10-29) | presence (server hub), shell, editors | a grant is given, visible, and taken back |
| WP-53 | **A version-control trait, semantic diffs, then Jujutsu:** history of a node; flow and table diffs; jj as the second system | planned | — | L | low | VC-20, 21, 23 ([[Version Control Requirements]]) | `moonkale-core` ★ (the trait), `extensions/git`, `editors/flow`, `editors/table` | a flow diff drawn on the canvas; the same views on a jj repository |
