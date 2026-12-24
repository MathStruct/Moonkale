---
title: moonkale-ext-review — crate notes
tags: [crate-notes, learning]
---
Notes for `moonkale-ext-review`, the Review panel (WP-80, opt-in). Rules and formats: `moonkale-learning`; why it is built so: [[ADR-0033 Published cards are rebuilt before they are shown]].

- `side.rs`: the panel at the side. Today's count, the cards still open, the collections (what one builds on is offered with it), new cards a day, export and import of the history.
- `card.rs`: one card in the main area. Hints, *show*, the four grades (keys 1 to 4) with the day each leads to, *don't know, keep it hidden*, *not now*, undo.
- `desk.rs`: the state both show, and everything that stores or gets something, one task at a time. An event is stored before it counts.
- `fetch.rs`: gets files from `SITES` only (https, one host, redirects within it, 16 MiB, 60 s). A site that begins to publish items has to be added there, as in the learning app's `library.ts`.
- `keep.rs`: the table `learning` of the client-local store. Published files are kept on desktop and phone for a life without a network; in a browser they stay in memory.

Commands: `review.show`, `review.today`. Browser suite: `review.mjs`, which answers for mathstruct.org itself.
