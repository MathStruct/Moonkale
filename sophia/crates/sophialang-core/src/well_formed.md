#implementation

> The mandatory checks of a stored definition: `Checker::check(id)` gives its faults, `check_at` each with its [[definition]] place (`None`: the definition as a whole; of several equal faults, the first place; a fault of a `match` case is at its body). Source: `well_formed.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]] §7 (SR-78); [[Backlog Sophialang]] B-129; issue 31, item 6. code: [[load]], [[term]], [[definition]].

The checks run on definitions that already have an id, so they cannot change one. Nothing in the core or the store refuses to hash, keep or read an ill-formed definition. `sophia build` refuses a tree that has one, and `sophia check` lists those of a store.

| rule | what is checked |
|---|---|
| shape | the kind goes with the declared type and the body (a method has both, a test no type, a postulate no body); a rule's weight is a number, not NaN |
| scoping | every variable is bound; references and group members exist |
| constructors | the type is a `data` or a struct; the number is in range; no `Con(Bool, j)`; a case names as many fields as the constructor has; no two cases for one constructor |
| erasure | a usage-0 variable is not used where a value is computed |
| usages | a function's parameter that is not unrestricted says what its signature says; the same for a pattern's fields and the constructor's type |
| arity | a definition or constructor gets at most the arguments its type takes |

**Where a value is computed.** Types, annotations, motives and a hole's type do not compute. Neither does an argument whose parameter the callee's type erases. The arguments of a type compute where the type itself does: `Array.empty(List(A))` keeps `List(A)`, so `A` cannot be erased there (B-131, slice c). The callee's type is read from a definition, a constructor, the function itself, or the declared type of a variable. Where nothing is known of the callee, the argument counts as computed. Rules are matched, not run, so nothing in them is erased.

**`getindex` given a type first** is the typed literal `T[a]`, so that argument is computed and cannot be erased ([[Array Values]]). A user's method that takes a type first is never reached.

**A call of a generic function:** which parameters its methods erase is not known here. A type parameter of the caller, or a type made with it, may be given to it (`size(A, xs)`, B-131); any other erased variable may not, and none to an operator.

**Usages.** The text form writes a parameter's usage in the signature only, and stores "unrestricted" on the function. So "unrestricted" there means "see the signature", and a variable is erased when either of the two says so.

**Arity** is reported only when the result is sure to be no function: a `data`, a built-in type other than `Any`, `Type` or `Prop`. `id({A::Type}, x::A)::A` may give back a function, and then `id(Int64 --> Int64, f, 1)` is right.

**Structs** are nominal, so their fields come from their layout, through `Definitions::declaration`. A struct without a known layout is not checked. A struct has one constructor, number 0 in a `match`; it is called as `App(Nominal(s), fields)`, or as `Con(Nominal(s), 0)`.

**Not here:** types, and whether a `match` has all its cases (B-130). The number of arguments of a relation in a rule: a relation's signature joins it in the store and is not part of the rule. Holes and unresolved names are allowed.

A definition is walked with a list of work and one shared environment, so any depth works. The interfaces read (not the bodies) are kept for the next definition. At most 20 faults are given for one definition.

Tests: `tests/well_formed.rs`, a refused and an accepted example for each rule, and all combinations of kind, type and body.

**A struct's type parameters** (B-126) are bound in its fields. Its constructor takes them before the fields, a case of a `match` names both, and `Dual(Float64)` with exactly the parameters is a type. An erased one (`{T::Type}`) follows the rules of any erased argument.
