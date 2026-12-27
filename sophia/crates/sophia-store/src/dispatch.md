#implementation

> Multiple dispatch over a store's method tables: resolution as a recorded fact, and which facts a change of the table makes stale. Source: `dispatch.rs`.
>
> Sources: [[SP-006 Open method tables versus content addressing]] (the design); [[Dispatch Invalidation]] (E-3, the rule's measurement). code: `dispatch.rs`, `tests/conformance.rs` (`dispatch_facts_follow_what_changed`), `sophia-ingest/tests/dispatch_store.rs`

- **`Ty`, `Lattice`** (moved from `sophia-ingest`'s [[invalidation]], which uses them from here): a signature type and the small nominal hierarchy. `overlap` errs towards yes, `subtype` says yes only when sure. A type parsed from stored bytes may nest 64 deep.
- **`reaches`, `may_change`:** the two halves of the rule, pure functions. "Strictly more specific" means `subtype` one way and not the other, so equivalent signatures written differently never shadow each other.
- **Facts:** `method-signature` (subject: the method; input: its content) and `dispatch` (subject: the caller; value: generic function, world, call signature, the methods reached; input: the relation's version). No new table and no log format: both are rows of the facts table. Their values are in the canonical field encoding.
- **`record_dispatch`** takes a world snapshot and resolves every call against it. Recording the same calls in the same world writes nothing.
- **`is_stale`** (in [[logic]]) sends a `dispatch` fact here. It compares the members in the fact's world with the current ones, so a table that returns to what it was makes the fact hold again.
- **`Dispatch::resolution`:** no method, one, ambiguous (an exact signature and two or more), or several (decided at run time).

## What it does not do

- Signatures are recorded by a front end. No front end reads them from stored definitions yet: for Julia they come from Julia (`dispatch_facts.jl`), and sophialang methods have no text yet (B-123 step b).
- Type parameters: a type variable never covers anything, so a parametric method that cannot apply may be kept as reached (B-115).
- Ambiguity is reported for a call, not when a method is added.
- Recording a `dispatch` fact in a world takes a snapshot of every method table; the cost on a large store is not measured.
