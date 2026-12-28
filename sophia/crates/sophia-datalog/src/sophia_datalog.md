#implementation

> The crate root of `sophia-datalog`, the Datalog engine without a store (ADR-0038). Source: `sophia_datalog.rs`.
>
> Sources: [[SPEC-007 Sophia Query Language]]; ADR-0038 (Moonkale's decisions). code: `sophia_datalog.rs`

- The query IR ([[sophia/crates/sophia-datalog/src/ir|ir]]), syntax ([[sophia/crates/sophia-datalog/src/syntax|syntax]]), checks ([[sophia/crates/sophia-datalog/src/check|check]]), planner ([[sophia/crates/sophia-datalog/src/plan|plan]]), magic-set rewrite ([[sophia/crates/sophia-datalog/src/magic|magic]]) and native executor ([[sophia/crates/sophia-datalog/src/eval|eval]]). They were `sophia-query`'s until WP-20.
- A caller brings the facts: a [[schema]] (`Schema`, the base relations) and `Relations` (how to read them). `sophia-query` does this for a store ([[facts]]); Moonkale's graph queries will for a graph source.
- It depends on `sophia-hash` only (ids are digests). Moonkale crates may link it without the `sophia` feature, which `tools/check-deps.py` checks; keep it free of a store, a driver and I/O.
- `Error` is `Parse`, `Check` or `Limit`. A run fails with the caller's error type, which the engine's converts into.
