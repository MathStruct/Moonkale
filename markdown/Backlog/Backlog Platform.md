---
title: "Backlog Platform"
description: "Open work packages: Security, projects, publishing, CI and upkeep."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-23 | **Security issues, what is left.** #15 is closed: its last two races are accepted limits ([[Security]]). #20: the secret-existence oracle, presence rooms not bound to sources, agent sessions not bound to a folder; these wait for accounts (WP-48) | partial | — | M | medium | issue #20 | `server` | each has a test, or is recorded as accepted on [[Security]] |
| WP-40 | **Plot, the rest:** PDF and PNG export, which needs a new dependency | partial | Daniel (the dependency) | S | medium | [[Plotting Requirements]] | `extensions/plot` | a plot exports as PDF and PNG |
| WP-26 | **CI flakes:** the `stores` tree-row flake, and `live-preview-long`'s noisy bound (that suite is not in CI) | partial | — | S | low | [[How to Write Tests]]; CI runs | `packages/web/tests/e2e` | both pass repeatedly, `live-preview-long` under CI's load |
| WP-25 | **Projects** and cross-source links | planned | — | L | low | spec [[003]]; R-40, R-16 ([[Problem Ranking]]) | shell, state store | reopen two sources with duplicate names, preserve the selected source and report an unavailable source without silently retargeting the link ([[Projects and Sources]]) |
| WP-29 | **Reader mode,** the server half: read-only sources, visitor caps, deep links | planned | — | M | low | [[Publishing Sources]] | `server`, shell | a visitor without a token browses and queries a published folder |

**Not scheduled, way later:** WP-28, a stripped-down **static reader** web version ([[Publishing Sources]], "Revisited 2026-10-14"). The full web version stays the web target. Nobody picks this up until Daniel schedules it.
