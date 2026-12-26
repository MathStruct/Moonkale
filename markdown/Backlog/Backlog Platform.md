---
title: "Backlog Platform"
description: "Open work packages: Security, projects, publishing, CI and upkeep."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-23 | **Security issues, what is left.** #15: a writer that ignores advisory locks, and a parent folder swapped for a link between check and use. #20: the secret-existence oracle, presence rooms not bound to sources, agent sessions not bound to a folder; these wait for accounts (WP-48) | partial | — | S (#15), M (#20) | medium | issues #15 and #20 | `sources/project-fs`, `server` | each has a test, or is recorded as accepted on [[Security]] |
| WP-40 | **Plot, the rest:** the scrub cursor (needs WP-38) and PDF/PNG export, which needs a new dependency (Daniel) | partial | WP-38 | S | medium | [[Plotting Requirements]]; LT-12 | `extensions/plot` | the cursor follows a run's step; a plot exports as PDF and PNG |
| WP-26 | **CI flakes:** the `stores` tree-row flake, and `live-preview-long`'s noisy bound (that suite is not in CI) | partial | — | S | low | [[How to Write Tests]]; CI runs | `packages/web/tests/e2e` | both pass repeatedly, `live-preview-long` under CI's load |
| WP-25 | **Projects** and cross-source links | planned | — | L | low | spec [[003]]; R-40, R-16 ([[Problem Ranking]]) | shell, state store | per the spec |
| WP-29 | **Reader mode,** the server half: read-only sources, visitor caps, deep links | planned | — | M | low | [[Publishing Sources]] | `server`, shell | a visitor without a token browses and queries a published folder |

**Not scheduled, way later:** WP-28, a stripped-down **static reader** web version ([[Publishing Sources]], "Revisited 2026-10-14"). The full web version stays the web target. Nobody picks this up until Daniel schedules it.
