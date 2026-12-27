#planning

> Open backlog tasks: store semantics planned for later. Part of [[Sophia Backlog]], whose rules (rows, picking, closing) apply.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

## Store semantics, later

| id | task | status | needs | size | source | done when |
|---|---|---|---|---|---|---|
| B-046 | SP-002: propagating an edit of `f` to its dependants | planned (later) | — | M | [[SP-002 Propagating an update to dependants]] | a written design, then rows |
| B-047 | SP-004: operations that are not file-shaped (annotations, structural edits, rename as one entry, Fable S-15) | planned (later) | — | M | [[SP-004 Moonkale operations are file-shaped]] | an `Op` for each, with Moonkale |
| B-048 | SP-005: lineages under merge and fork | planned (later) | branches | M | [[SP-005 Lineages under merge and fork]] | merge rules specified |
| B-049 | Two identities declared equivalent with a proof, instead of merged | planned (later) | — | M | SR-02 | specified |
| B-050 | Attach proofs, optimisations, compiled code and benchmarks to queries (possible through annotations; nothing produces them) | planned (later) | B-018 | S | SR-93 | one producer exists and is tested |
| B-100 | Re-ingest removes what a package no longer defines: a name `jl.<pkg>.<Name>` whose binding is gone, and methods no longer in the package (today both stay, only changed names move). Order definitions by evaluation, not by file, so the last binding of a name across `include` wins (`the_last_binding_wins_across_include`, ignored until then). And decide what a record's `nominal_refs` are when two modules hold the same normalised body calling different generic functions: today one record carries both modules' uses | proposed | Daniel: what removal means for names others refer to | M | G-BUG-26 (1, 2, 4) of [[Review 2026-12-04 Gemini Carbon (external)]] and Codex's review of its fix | a re-ingest after a deletion leaves no name or method of the deleted definition; the `nominal_refs` rule written in SPEC-009 and tested |
| B-134 | An annotation records the versions of the relations it was checked against, as facts do with `Input::Relation`, so that a new method can make a proof stale ([[ADR-0031 Where annotations live]] §4). Today it has `inputs` digests only, and Moonkale calls a claim superseded from the names and lineages of its subjects alone. A change of the record, so perhaps of its id | planned | — | M | WP-19; SPEC-001 §8 | a checked proof about a generic function is reported stale after a new method, on every backend |
