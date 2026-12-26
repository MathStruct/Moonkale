#implementation

> Nominal ids computed from full names, for stores built from `.sph` files. Source: `named.rs`.
>
> Sources: [[SPEC-012 Sophialang Source Files]] §5; [[SPEC-001 Sophia Store v0]] §4.3. code: `named.rs`

A nominal id comes from a nonce, normally random (`Store::new_nominal`). Two clones that build a store from the same files must agree, so there the nonce is a hash of the full name. The built-ins do the same with their names ([[samples]], `builtin`), under another prefix.

The consequence is in SPEC-012 §5: a rename gives a new id, until the ids are frozen. A test pins one id, because changing the derivation would change them all.
