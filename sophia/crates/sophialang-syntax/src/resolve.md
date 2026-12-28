#implementation

> Name resolution shared by the parser and the printer, built-ins, and operator precedence. Source: `resolve.rs`.
>
> code: `resolve.rs`

- `Env` is the store as the syntax layer sees it: lookup by absolute path, constructor names, a struct's field count (`struct_fields`, `None` by default), names of a target. It must be `Sync`, because parsing runs on its own thread.
- `candidates(ns, path)` gives the innermost namespace first, then outwards, then the path as written.
- `BUILTINS` are the intrinsic nominal entities (types such as `Int64` and `Any`, operators such as `+` and `==`, and functions such as `length`, `size` and `vect`).
- `spellings(abs)` lists the ways to write a path, shortest suffix first. The printer takes the first one that resolves back.

**Spelling a segment** (2026-12-26, B-097). `spell_segment` writes a stored name segment as text: an identifier as it is, a keyword in backquotes, an operator with the backquotes it has. `segment` is its inverse, used by the parser: backquotes around an identifier only protect it (`` `let` `` is the segment `let`), around anything else they belong to the name. A store segment that is an identifier *inside* backquotes (`` `let` `` as stored, which `validate_path` allows) has no spelling, and prints as a hash.
- **Positions** (B-042): `INDEX_TYPE` and `INDEX_ID` pin the library type that `@index` stands for; `Based` gives an environment the reader's first position. To change `std/index.sph`, set the constant to the new id (the test over `sophia/lang` says which).
