---
title: "Backlog Platform"
description: "Open work packages: Security, projects, publishing, CI and upkeep."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 23 | **Security issues, what is left** of #15 (a writer that ignores advisory locks, and a parent folder swapped for a link between check and use) and #20 (secret-existence oracle, presence rooms not bound to sources, agent sessions not bound to a folder; left until accounts) | `sources/project-fs`, `server` | #20: accounts | S (#15), M (#20) | each has a test, or is recorded as accepted on [[Security]] |
| 26 | **CI flakes**: the `stores` tree-row flake, and `live-preview-long`'s noisy bound (that suite is not in CI) | `packages/web/tests/e2e` | — | S | both pass repeatedly, `live-preview-long` under CI's load |
| 25 | **Projects** (spec [[003]], R-40) and cross-source links (R-16) | shell, state store | — | L | per the spec |
| 29 | **Reader mode**, the server half: read-only sources, visitor caps, deep links | `server`, shell | — | M | a visitor without a token browses and queries a published folder |
| 40 | **Plot, the rest** ([[Plotting Requirements]]; quick look, database aggregation, saved specs, SVG export and live plots are built): the scrub cursor (LT-12), and PDF/PNG export, which needs a new dependency (Daniel) | `extensions/plot` | scrub cursor: 38 | S | the cursor follows a run's step; a plot exports as PDF and PNG |

**Not scheduled, way later:** WP-28, a stripped-down **static reader** web version ([[Publishing Sources]], "Revisited 2026-10-14"). The full web version stays the web target. Nobody picks this up until Daniel schedules it.
