---
title: "Backlog Website and Reviews"
description: "Work packages that share something with icosahedrite, the engine of the MathStruct sites: the flashcards in Moonkale, and what is left of the site's old engine in the notes."
tags: [planning, backlog, learning]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting).

These rows depend on [icosahedrite](https://github.com/MathStruct/Icosahedrite), the engine of the MathStruct sites. Daniel's icosahedrite session does them when Daniel asks for one, or the orchestrator gives them out (Daniel, 2026-12-26). None is urgent.

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 83 | **Reviews, the rest of WP-81** ([[ADR-0033 Published cards are rebuilt before they are shown]]). In this order: decks from the notes of an open vault, not only from published sites; the history kept in step between devices without a file. Program cards stay out until Daniel decides: their frame would run in a window that can write files (Q-ADR-0018 of icosahedrite) | `extensions/review`, `services/learning` | 81 | M each | a card written in an open note is asked the same day, with the same dates as in the learning app |
| 84 | **Sophia's notes describe the old site**: `sophia/README.md` (section *Website*, and the layout above it), `sophia/vault/Design/Repository Layout.md` and `sophia/vault/Start Here.md` speak of Quartz, a `site/` folder and a deployment of its own. The site is built from this repository by `site/build.sh`, with icosahedrite | docs only | — | S | the three notes say how the site is built now |

**The engine's version.** `site/build.sh` names the commit of the engine the site is built with. A newer one is taken by changing that line. Before: build with both (`ICOSAHEDRITE_DIR=<checkout> site/build.sh`), and compare with `tools/parity.ts compare` of the engine's repository; no page and no link may be lost.
