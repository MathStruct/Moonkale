#implementation

> Multiple dispatch over a store's method tables: resolution as a recorded fact, and which facts a change of the table makes stale. Source: `dispatch.rs`.
>
> Sources: [[SP-006 Open method tables versus content addressing]] (the design); [[Dispatch Invalidation]] (E-3, the rule's measurement). code: `dispatch.rs`, `tests/conformance.rs` (`dispatch_facts_follow_what_changed`), `sophia-ingest/tests/dispatch_store.rs`

- **The rule** (`Ty`, `Lattice`, `reaches`, `may_change`) is `sophialang-core`'s [[sophia/crates/sophialang-core/src/methods|methods]], and the same names are here. The interpreter chooses methods by it too.
- **Facts:** `method-signature` (subject: the method; input: its content) and `dispatch` (subject: the caller; value: generic function, world, call signature, the methods reached; input: the relation's version). Both also have as inputs the structs and abstract types that their signature names or that are above these (`TypeDecl::parent`), at their versions: with another parent, a call reaches other methods though no method changed (B-115). A dispatch fact whose types have moved is stale, and a signature whose types have moved counts as none. No new table and no log format: both are rows of the facts table. Their values are in the canonical field encoding.
- **`record_dispatch`** takes a world snapshot and resolves every call against it; `record_dispatch_in` does so in a world that was snapshot before. Recording the same calls in the same world writes nothing.
- **`is_stale`** (in [[logic]]) sends a `dispatch` fact here. It compares the members in the fact's world with the current ones, so a table that returns to what it was makes the fact hold again.
- **`Dispatch::resolution`:** no method, one, ambiguous (an exact signature and two or more), or several (decided at run time).

## What it does not do

- Signatures are recorded by a front end: for Julia they come from Julia (`dispatch_facts.jl`). For sophialang [[sophia/crates/sophialang-core/src/methods|methods]] reads them from the definition, and `sophia test` records them where it needs them ([[test_results]]).
- Type parameters: a type variable never covers anything, so a parametric method that cannot apply may be kept as reached (B-115).
- Ambiguity is reported for a call, not when a method is added.
- Recording a `dispatch` fact in a world takes a snapshot of every method table; the cost on a large store is not measured.
