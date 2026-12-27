#implementation

> A two-relation schema (`def`, `refs`) for the engine's own unit tests. Source: `test_schema.rs`.
>
> Sources: ADR-0038 (Moonkale's decisions). code: `test_schema.rs`

The engine's behaviour is tested through `sophia-query`'s tests, over a real store on every backend.
