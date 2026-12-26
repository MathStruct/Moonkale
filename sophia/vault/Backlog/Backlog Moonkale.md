#planning

> Open backlog tasks: the Moonkale edit loop and the folder store. Part of [[Sophia Backlog]], whose rules (rows, picking, closing) apply.

> Sources: [[Sophia Backlog]], [[Sophia Status]].

## Moonkale and the folder store (SR-125)

| id | task | status | needs | size | source | done when |
|---|---|---|---|---|---|---|
| B-098 | `write_text` in one write transaction: the token check, new names, every group member's update and the memberships, so a concurrent edit of a covered name (or a relation's signature) conflicts before anything is written; today a save is several store writes and only the expected seqs are fixed ([[Review 2026-12-04 Gemini Carbon (external)]], G-BUG-15 review points 1 to 5) | planned | B-060's one-transaction write path | M | G-BUG-15; SPEC-004 §3b | a test that edits a group member between the second check and the writes (hook in `edit.rs`) gets `Conflict` with nothing of the save written |
| B-060 | `Interface::accept_text(namespace, text, token)`: apply a `propose_text` text in one transaction: names added, retargeted, renamed (same content) and **removed** (SR-155), memberships, the token checked inside; plus the proposal's guard against concurrent writes (Mistral's F1) | planned | Daniel: build together with B-010? (proposed: yes) | M | SPEC-010 §8; SR-155; [[Review 2026-11-17 Mistral B-003 (external)]] F1, F5 | SPEC-010 §8's acceptance 1 to 4 pass on four backends |
| B-005 | B-15, the rest of the edit loop: the change feed (Moonkale polls every 500 ms), the workspace's re-fetch, paint on Daniel's desktop | planned | Moonkale | M | SR-83, SR-125; [[Milestones]] order item 2 | a measured edit-to-paint latency in [[Benchmark Results]], with Moonkale's revision |
| B-103 | Annotations on an annotation or a nominal entity show their `Annotates` edge from the subject's side too ([[Audit 2026-12-22]], issue #54) | planned | — | S | SPEC-004 §2 | `neighbours(subject, In)` returns the edge for a definition, an annotation and a nominal entity on every backend |
| B-006 | X-1, X-2: where the shared normaliser lives (its own repository or Sophia), and a registry of foreign normalisers instead of the `moonkale-wp66` prefix | proposed | Daniel, Moonkale | L | [[Review 2026-11-10 Fable (external)]] X-1, X-2, X-3 | a decision (S-ADR) Daniel and Moonkale accept; then rows for the move |
| B-105 | What is left of G-BUG-14 and 16 in `sophia-interface`: `MethodOf` from the method's side, `Calls`/`References` of nominal entities, `sophia:InLineage` in `all`; an edit that changes a nominal entity's kind or leaves a rule's membership on its old relation; `create_text`'s version; `export` that `propose_text` cannot read back | planned | — | M | issues #35 and #37; [[Review 2026-12-04 Gemini Carbon (external)]] | one failing test per finding first, then passing on every backend; each verdict in the review note |
