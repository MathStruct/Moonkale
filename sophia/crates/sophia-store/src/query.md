#implementation

> Results and limits of read-only text queries. Source: `query.rs`.
>
> Sources: [[SPEC-001 Sophia Store v0]] §11; [[SPEC-004 Moonkale Interface]] §5. code: `query.rs`

`Table` (columns, rows of `Value`, `truncated`), `QueryLimits` (row cap, step budget, byte budget, deadline), and `VIEWS`, the names of the views a query may read.

**The byte budget** (Fable's review, 2026-11-10, [[Review 2026-11-10 Fable (external)]], S-3): `max_bytes` (default 64 MiB) cuts a result when its values pass it, and sets `truncated`. `max_value_bytes`, at most 16 MiB, bounds each single value the backend computes. `Value::size` is a text's or blob's length, or 8 bytes otherwise.

**Over the step budget** (B-133) is `StoreError::OverBudget { steps_k }`, not a refusal. SQLite counts in units of 1000 virtual-machine steps; DuckDB interrupts after `max_steps_k` milliseconds.

**The deadline** (B-099, G-BUG-19): `deadline: Option<Duration>`, `None` by default. A passed deadline is `StoreError::Deadline { after }`; a zero deadline refuses before the statement runs. SQLite looks in its progress handler (every 1000 virtual-machine steps), before the statement and between rows; one long instruction is not cut short. DuckDB's interrupt timer takes the step budget or what is left of the deadline, the sooner. An interrupt that arrives between the last check and the start of the statement is lost, as for the step budget. `wasm32-unknown-unknown` has no clock, so there it is not enforced. Tests: `sqlite_stops_at_the_deadline`, `duckdb_stops_at_the_deadline` (`tests/conformance.rs`).
