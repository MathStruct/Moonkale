#implementation

> Translation of a query into SQL for SQLite: one recursive common table expression per local predicate, over the base tables. Source: `sql.rs`.
>
> Sources: [[SPEC-007 Sophia Query Language]] §7; SQLite, *The WITH Clause*. code: `sql.rs`

- Positive literals become `FROM` items, shared variables become equalities, negation becomes `NOT EXISTS`, `startswith` becomes a byte comparison `substr(CAST(… AS BLOB), …) = …` (SQLite's `length` of text stops at a NUL; the empty prefix is tested apart, since `substr` of an empty blob is NULL), `count` becomes `count(DISTINCT …)` with `GROUP BY` over the outputs that are columns. An output bound to a constant is not grouped: SQLite reads an integer in `GROUP BY` as a column ordinal (G-BUG-18). With only constant group outputs, `HAVING count(*) > 0` keeps an empty input from giving a row; a bare `count` of nothing is one row of 0, natively too.
- Parameters and constants are inlined as literals (`X'…'` for ids; `CAST(X'…' AS TEXT)` for text holding a NUL, which a SQL string cannot).
- Mutual recursion and non-linear recursion return `Error::Unsupported`. The native executor still runs those queries: SQL is a target, not the definition.
- The generated SQL reads the base tables (`t_*`) so their indexes apply; it runs through `Sqlite::query_compiled`, which keeps the read-only authorizer and the step budget.
