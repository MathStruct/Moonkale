#planning

> Open backlog tasks: store semantics planned for later. Part of [[Sophia Backlog]], whose rules (rows, picking, closing) apply.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

## Store semantics, later

| id | task | status | needs | size | source | done when |
|---|---|---|---|---|---|---|
| B-046 | SP-002: propagating an edit of `f` to its dependants | planned (later) | — | M | [[SP-002 Propagating an update to dependants]] | a written design, then rows |
| B-047 | SP-004: operations that are not file-shaped (annotations, structural edits, rename as one entry, Fable S-15) | planned (later) | — | M | [[SP-004 Moonkale operations are file-shaped]] | an `Op` for each, with Moonkale |
| B-102 | The first normaliser change (`sophialang-core@0` to `@1`, on `sophia-review-gemini-triage`): write the migration of SPEC-006 §6 (`migrated_to` relations), or record that no store needs keeping ([[Audit 2026-12-22]], issue #53) | proposed | Daniel decides, before that branch merges | M | SR-88; SPEC-006 §6 | a store with `@0` definitions migrates and answers for old ids; or the decision stands in SPEC-006 |
| B-104 | `Record::verify`, `Store::verify` and `check_components` check that a component's members agree on language, normaliser and size, and that the indices are `0..size` ([[Audit 2026-12-22]] finding 11, issue #26) | planned | — | S | issue #26 | forged size, repeated index and mixed normaliser are each refused by a test on every backend |
| B-048 | SP-005: lineages under merge and fork | planned (later) | branches | M | [[SP-005 Lineages under merge and fork]] | merge rules specified |
| B-049 | Two identities declared equivalent with a proof, instead of merged | planned (later) | — | M | SR-02 | specified |
| B-050 | Attach proofs, optimisations, compiled code and benchmarks to queries (possible through annotations; nothing produces them) | planned (later) | B-018 | S | SR-93 | one producer exists and is tested |
