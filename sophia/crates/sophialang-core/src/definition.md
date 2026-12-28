#implementation

> sophialang definitions: kinds, declared types, bodies. Source: `definition.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]] §1. code: `definition.rs`

- **Content-addressed kinds:** `method`, `constant`, `data`, `layout`, `relation`, `rule`, `test`, `postulate`.
- **Nominal kinds:** `generic`, `struct`, `abstract`, `primitive` (`NominalKind`). They are not definitions: the store creates them with fresh ids (SPEC-001 §4.3).
- **Bodies:** none (a postulate or relation), a term, constructors (`data`), fields (`layout`; field names are hashed because `x.r` observes them), or a rule (logic variables, head, premises, an optional declared weight).

`is_incomplete` is true if any hole or unresolved name occurs.

`Place` says where in a definition a subterm is: which of its `terms()`, and the child numbers down as `Term::children` counts them. `Definition::at` finds it. Checkers report places; they are display data and no part of an id.

**Type parameters** (B-126): a layout's declared type is `(T::Type) --> Below(P)`, its parameters and its parent, and its fields stand below the parameters. `type_parameters` gives them, and `struct_constructor` the type of the constructor made from them: `(T::Type) --> field --> … --> Dual(T)`.
