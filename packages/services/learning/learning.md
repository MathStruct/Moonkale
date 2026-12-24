---
title: moonkale-learning — crate notes
tags: [crate-notes, learning]
---
Notes for `moonkale-learning` (WP-80, [[ADR-0033 Published cards are rebuilt before they are shown]]): the rules of learning with the cards of the MathStruct sites. Pure: no I/O, no clock, no Moonkale types. The contract is Q-SPEC-003 of `MathStruct/Icosahedrite`.

- `items`: the published files (`read_site`, `read_page`; 16 MiB, format 1 only, the site or page has to be the one asked for) and `Library`, what follows from them: collections, the cards of the chosen ones, moved pages, and what a page requires (§9; an explicit stack, since the lists come from outside).
- `events`: the history and its file (`read`, `write`, `unite`). Fields it does not know are kept. A line that cannot be read is reported, not fatal.
- `dates`: `states` computes when each item is due (§7: FSRS-6 with its default parameters; whole days that begin at 4:00; the first grade of a day counts; pauses of open items). `due_after` gives the day after each grade.
- `queue`: what to ask today. Due first, then new ones, last what was put off; one gap of a card a day.
- `html::rebuild`: published HTML made anew from an allow-list. **Everything shown as HTML goes through it.**

Tests: `tests/histories.json` is a copy of `test/histories.json` in `MathStruct/Learning`; when the app's changes, copy it again. `tests/html.rs` has the attacks and 20,000 random mixtures; the fuzz target is `published_html`. `MOONKALE_ITEMS_DIR=<built site>/static/items cargo test -p moonkale-learning --test corpus -- --nocapture` says what a real site loses.
