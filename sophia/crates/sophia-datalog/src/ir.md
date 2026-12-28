---
aliases: [sophia/crates/sophia-query/src/ir]
---
#implementation

> The query IR: sorts, values, terms, atoms, literals, rules, the select, and `Names` (display data), over the base relations of a schema `B` ([[schema]]). Source: `ir.rs`.
>
> Sources: [[SPEC-007 Sophia Query Language]] §2–§3. code: `ir.rs`

- `Pred<B>` is a base relation of the schema or one the query defines by rules.
- A `Query` is parameters (sorts), local predicates (arities), `Rule`s, and one `Select` whose outputs are variables or `count(v)`.
- Variables are numbered per rule; names live in `Names`, never in the IR, exactly as sophialang keeps names out of hashed terms.
