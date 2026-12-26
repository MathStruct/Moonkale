#implementation

> Julia modules through `moonkale-content-id`'s module-level resolver (normaliser v5; [[SPEC-008 Module-Level Julia Resolution]]). Source: `module.rs`. The prototype that was here was ported into the crate from Sophia `eb549c6`.
>
> Sources: [[SPEC-008 Module-Level Julia Resolution]]; Moonkale `packages/services/content-id/src/julia.rs` (`dacef2e6`, v7: nothing inside a call is a unit). code: `module.rs`, `tests/module.rs` (against `golden-moonkale/module.tsv`), `examples/generic_calls.rs`

- `package_root(dir)`: `src/<name>.jl` from `Project.toml` (the caller's job, SPEC-008 §4). `name` is the top-level `name = "…"` or `'…'` (not a TOML parser) and must be a Julia identifier, so it cannot be a path (2026-12-26, issue #42).
- `discover(root)`: reads the files in include order with the crate's `includes`; literal includes only, others recorded as dynamic; bounded by the crate's constants. A file is read once per module it is included into (2026-11-19, [[Julia Conformance]] part 9: before, a file included into two modules was read once, into the first). An include of a missing file fails the whole discovery, even in a branch Julia never evaluates (part 9, left open). Every file must lie inside the package (the root file's directory, or its parent when that is `src`), checked on the canonical path, so an absolute include, `..` or a symbolic link out of the package is refused (2026-12-07, G-BUG-25 of the Gemini review of 2026-12-04; test `includes_stay_inside_the_package`). Since 2026-12-26 (B-108) the byte limit applies before a file is read, and a file that includes itself from another module (a `module` block around the `include`), which recursed until the thread's stack overflowed, is recorded as a dynamic include. The walk keeps its own stack.
- `ingest`:
  - calls `julia::module`, which resolves and identifies the whole module under one module budget;
  - rebuilds each identified definition's canonical parts from the crate's references, for the record bytes (the same input gives the same encoding);
  - builds records with Moonkale's ids.
- **`uses_generic`:** the crate's `calls_generic` (scope-aware since v6), mapped to the definition around each span. It becomes records' `nominal_refs` (the store's `uses(d, g)`), which do not affect ids.
- **Generic functions are module-qualified (2026-10-20):** each definition gets the crate's module path, and `julia_scopes` over all files (with each file's include base) decides which methods extend another module's function. `uses_generic` names a generic as module path plus name.
