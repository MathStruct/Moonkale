#implementation #algorithm

> Recursive groups: strongly connected components, and the canonical order of a component's members. Source: `component.rs`.
>
> Sources: Tarjan, *Depth-First Search and Linear Graph Algorithms*, SIAM J. Comput. 1972; Moonkale Code Graph Schema, "WP-66 normalizer v1 → Recursive components" (the ordering rule, adopted unchanged); [[Adopting from Unison]] row 4 (Unison's different ordering). code: `component.rs`
>
> Theory: [[Theory of the v0 Store]] §1.

## `strongly_connected`

Iterative Tarjan, so deep reference chains cannot overflow the stack. It returns components **dependency-first**: a component comes after every component it references. That is the order in which digests can be computed, because a reference to an earlier component is written as that component's finished digest.

## `canonical_order`

For each member as a candidate root:
1. A first-visit traversal assigns indices (breadth-first over members, stream order within a member).
2. Every member is encoded with those indices, and the encodings are concatenated in index order.

The smallest serialisation wins. When several roots tie, each member gets its smallest index across them.

**The quotient** (2026-10-20, after the external review):
- Members that share that index are related by an automorphism of the group. If two minimal roots give the same serialisation, the map between their indexings preserves every member's bytes.
- So they compute the same thing, and form **one class**.
- Classes are numbered densely in order of their index, with one representative per class and references written as classes. That collapsed group is what the store keeps, so it is **ordered again as a group of its own**, until a round collapses nothing; each member's index is its class's index in the last round, and `classes` is the stored size.

**Why the second ordering** (2026-12-07, G-BUG-01 of the Gemini review of 2026-12-04): the class numbers from the ties are not the quotient's canonical order. A reference that pointed to another member of the same class becomes a self-reference in the quotient, which can change which root wins. Four members `A(@2,@3) A(@3,@2) B(@3,@0) B(@2,@1)` (automorphism (0 1)(2 3)) ordered with `A` first, while their stored quotient `A(@1,@1) B(@1,@0)` ordered with `B` first, so saving an unchanged group gave it new ids. Tests: `a_two_class_quotient_orders_like_its_group`, and `every_quotient_orders_like_its_group`, which orders two-sheet covers of random graphs and their stored quotients (4847 of 40 000 differed before the fix). This changed ids, so `sophialang-core`'s normaliser went to `@1`; Moonkale's `moonkale-content-id` had the same defect and went to version 9.

So `f() = g(); g() = f()` is one class, with bytes identical to `h() = h()`.

**The bug this fixed:** the first version gave symmetric members a shared index (and id) but still counted and serialised them as separate members. The store kept one record for a "two-member" component, and verification failed on both backends (`crates/sophia-store/tests/symmetric.rs` reproduces it).

All candidates share one byte `Budget`, so a large recursive group fails with an error instead of taking unbounded time.

## Difficulties

- The quotient is by automorphism, not by bisimilarity: members that unfold identically without a symmetry relating them keep separate classes (`bisimilar_members_that_are_not_automorphic_stay_apart`). Whether ids should respect bisimilarity is [[RQ-001 Recursive Groups up to Bisimilarity]]. [[Hashing and Identity]] and [[Cycle Hashing]] describe a colour-refinement algorithm that is not the one implemented.

- The cost is quadratic in the component's size (n roots × n members). Real recursive groups are small (the synthetic corpus uses pairs), but a generated or macro-expanded group of thousands would hit the budget. The error is typed, and the definition cannot be stored. → a later problem note if it happens on real code.
- Unison orders cycles differently (by members' hashes with the cycle removed). Sophia follows Moonkale for consistency. Unison's own hashes are kept as an attribute when Unison code is ingested.
