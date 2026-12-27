#implementation

> A place in a definition, the same for its source and its stored form (B-130b). Source: `path.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]]. code: `path.rs`, [[well_formed]], [[elab]], [[sophia_build]]

- **`TermPath`:** a part (declared type, body, a constructor, a field, a rule's head or premise, or the definition as a whole) and child indices in the order of `Term::children`.
- The normaliser replaces references inside a term and never reshapes it, so a path computed on a stored definition names the same node as in the elaborated one.
- It is never hashed or stored: it changes no id.
- Used for faults ([[well_formed]]); the type checker of B-130a is to use it too.
