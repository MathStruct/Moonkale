#planning

> Open backlog tasks: store semantics planned for later. Part of [[Sophia Backlog]], whose rules (rows, picking, closing) apply.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

## Store semantics, later

| id | task | status | needs | size | source | done when |
|---|---|---|---|---|---|---|
| B-046 | SP-002: propagating an edit of `f` to its dependants | planned (later) | — | M | [[SP-002 Propagating an update to dependants]] | a written design, then rows |
| B-047 | SP-004: operations that are not file-shaped (annotations, structural edits, rename as one entry, Fable S-15) | planned (later) | — | M | [[SP-004 Moonkale operations are file-shaped]] | an `Op` for each, with Moonkale |
| B-104 | `Record::verify`, `Store::verify` and `check_components` check that a component's members agree on language, normaliser and size, and that the indices are `0..size` ([[Audit 2026-12-22]] finding 11, issue #26) | planned | — | S | issue #26 | forged size, repeated index and mixed normaliser are each refused by a test on every backend |
| B-048 | SP-005: lineages under merge and fork | planned (later) | branches | M | [[SP-005 Lineages under merge and fork]] | merge rules specified |
| B-049 | Two identities declared equivalent with a proof, instead of merged | planned (later) | — | M | SR-02 | specified |
| B-050 | Attach proofs, optimisations, compiled code and benchmarks to queries (possible through annotations; nothing produces them) | planned (later) | B-018 | S | SR-93 | one producer exists and is tested |
| B-100 | Re-ingest removes what a package no longer defines: a name `jl.<pkg>.<Name>` whose binding is gone, and methods no longer in the package (today both stay, only changed names move). Order definitions by evaluation, not by file, so the last binding of a name across `include` wins (`the_last_binding_wins_across_include`, ignored until then). And decide what a record's `nominal_refs` are when two modules hold the same normalised body calling different generic functions: today one record carries both modules' uses | proposed | Daniel: what removal means for names others refer to | M | G-BUG-26 (1, 2, 4) of [[Review 2026-12-04 Gemini Carbon (external)]] and Codex's review of its fix | a re-ingest after a deletion leaves no name or method of the deleted definition; the `nominal_refs` rule written in SPEC-009 and tested |
| B-106 | The backends agree at the edges, and the folder store's edge cases: `log_since` at large numbers, `names_under` on an exact name, empty checker strings, NUL in kinds; a name both in `names` and `generics`, nominal targets taken over, `give_truth` and methods added in the store, `text_source` over several transactions; what is left of the DuckDB guard (`;` in a string, the timer's reset) | planned | — | M | issues #32, #33 and #34 | one failing test per finding first, in the conformance suite where it concerns every backend; each verdict in the review note |
