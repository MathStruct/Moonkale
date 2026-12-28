#implementation

> The `sophia` command. Source: `main.rs`.
>
> Sources: [[Milestones]] M1. code: `main.rs`

```sh
sophia [--store PATH] [--backend sqlite|redb] init | sample | gen N [SEED] | ls [PREFIX] | show NAME|ID
       | deps NAME|ID | log [SINCE] [LIMIT] | verify | stats | sql QUERY
```

- The default store is `.sophia/store.sqlite` (or `.redb`, `.lmdb`, `.duckdb`).
- **Reading commands** (`ls`, `text`, `profile`, `show`, `deps`, `log`, `verify`, `stats`, `sql`, `query`, `reconstruct`) open the store read-only and fail when there is none. `edit` and `profile NAME` write, but also need an existing store. Only `init`, `sample`, `gen`, `add`, `ingest-code`, `ingest-mm` and `query --save` make one.
- **`build FOLDER`** (B-120, [[sophia_build]]): builds the store from the folder's `.sph` files and `sophialang.toml`. The files are read, checked and hashed first, so an error neither changes a store nor makes one. It prints the names added (`+`), removed (`-`) and changed (`~`), captured names as warnings, and definitions with holes. A later `edit` of such a store is refused: change the files.
- **`check`** (B-129, [[well_formed]]): lists the store's sophialang definitions that break a rule of SPEC-003 §7, and exits with a failure if there is one. It changes nothing.
- **`test`** (B-128, [[test_results]]): runs the store's `test`s that have no result yet, keeps the results as facts, and prints all of them. **`test FOLDER`** (B-127) runs every `test` of a folder's `.sph` files; it needs and makes no store. Both exit with a failure if a test is false or cannot run.
- `add NS FILE`: code names its own definitions; a stored query is saved as `NS.name`, with the name after `query`, or the file's stem for a `select`.
- `--store` or `--backend` without a value exits 2.
- `show` prints the **core form** (Rust `Debug`) until the `julia` profile's printer exists (M2).
- `sql` runs through the read-only guard (SQLite only).
- `verify` rehashes every definition.
- Names and ids are interchangeable arguments, and an unambiguous hex prefix works too, for definitions and nominal entities.

**Known rough edge:** piping into `head` panics with "Broken pipe" instead of exiting quietly.

**`sophia query Q [ARG..]`** (2026-10-20): Q is query text, `@FILE`, or the name of a stored query. Arguments follow the parameters in order; an `Id` argument may be a name. `--explain` prints the canonical text, the id, the result type and the program the executor runs (with magic sets, in Datalog notation). `--sql` prints the SQL translation. `--plain` runs without magic sets. `--save NAME` stores the query and runs nothing, so it is refused with `--explain`, `--sql` or `--plain`.

Tests: `tests/review_gemini.rs` (issue 41) runs the built command.

**`sophia verify`** (2026-11-08) counts three outcomes: valid, failed, and records from another tool's normal form, for which only the component size is checked ([[logic]]). It fails only on the second.
