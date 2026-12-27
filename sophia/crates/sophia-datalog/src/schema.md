#implementation

> What the engine is told about the facts. Source: `schema.rs`.
>
> Sources: ADR-0038 (Moonkale's decisions). code: `schema.rs`

- `Schema` is implemented by the type that lists the base relations, so the IR is typed over it (`Pred<B>`, `Query<B>`) and no run can mix two schemas. It gives each relation's name, column sorts, the columns it can be probed by, which of those lookups are wide, and the column it can be read by prefix.
- `Relations` reads them: `probe`, `scan`, `prefix`. It only fetches; the executor memoises and charges what it gets to the run's limits.
- The executor is generic over `Relations`, not `dyn`: these calls sit inside the join.
- A schema's version name is not in the trait. Whoever gives queries an identity or saves them adds it (`sophia-query`: `store-base-v0`).
