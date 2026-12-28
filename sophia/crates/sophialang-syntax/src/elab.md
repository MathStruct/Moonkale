#implementation

> Elaboration: surface items → core definitions. Source: `elab.rs`.
>
> Sources: [[SPEC-003 Sophialang Core v0]]. code: `elab.rs`

Names are resolved in this order:
1. local binders (de Bruijn indices);
2. other items of the same text (`Term::Draft`, so recursive groups written together hash together);
3. the store, from the innermost namespace outwards ([[resolve]]);
4. built-ins;
5. `T.c` constructors (via the data type's constructor names);
6. otherwise `Unresolved`, with a warning.

`@index(k)` (B-042) becomes `std.index.Index.offset(k - base)`, the base from `Env::index_base` (1, unless the reader's profile says 0); [[resolve]] holds the type's name and pinned id. In a source tree the type is still a draft, so [[sophia_build]] compares the id after hashing.

`@unresolved("a", "b")` skips this order: it is always `Unresolved`. The printer writes it where the plain name would resolve or does not lex. `@motive(M)` after a match's scrutinee type sets the match's motive. Binders of patterns and rules keep their usage and implicitness.

`function f(params)::R body` becomes a Π chain plus a λ chain. An untyped parameter has type `Any` (Julia's rule, SR-29). Binary operators become calls of the built-in generic functions, and so do the brackets: `[a, b]` is `vect(a, b)`, `v[i]` and `T[a]` are `getindex`, whatever a namespace calls by these names. `match e :: T` takes its constructor names from `T`.

A `relation` becomes `Item::Relation`. The interface creates the nominal entity (S-ADR-0009).

A `struct` becomes `Item::Struct` (B-123): a nominal entity whose one member is its layout (`Kind::Layout`, the field names and types, both hashed). `Item::nominal_kind` tells the two apart from a definition. A constructor is a call of the struct's name, `Circle(1.0)`. A struct is read by a `match` with one case, number 0, named as the struct is (any of its names). Two fields of one name are refused. The number of fields a call or a case gives is not checked here: B-129.

**An explicit-stack elaborator (2026-10-24).** `Elab::expr` runs steps (`Eval`, `Push` / `Pop` / `Truncate` of scope names, `MatchCases`, `Build`) instead of recursing; a match's constructors are resolved by a `MatchCases` step once its data type is elaborated. The scope is indexed by name (`Scope`), so a variable's de Bruijn index costs O(1) instead of a scan. Same terms as before (20 000 random round trips, the sample, 300 generated definitions saved back unchanged); any depth on every target.

**`match` on `Bool`** (B-125): the cases `false` and `true` are numbers 0 and 1 (`resolve::BOOL_CASES`). `Bool.true` as a value is not a constructor and stays unresolved: the literal is the only form.

**Places** (B-130b): beside each value it builds, the elaborator keeps a node with its source range ([[places]]). `elaborate_in_tree` returns them; no term holds one.

**`generic` and `method`** (B-123). `generic f` is an item with no definition. `method path(…)` is a function's text; its path must name a `generic` of the same text or tree, or, in an editor's text, a nominal entity of the store (which [[generic_text]] checks is a generic function). A built-in operator or function may be named too (`method +(…)`, [[builtin_methods]]); `==` and `!=` not yet. A method has no name: the parser calls it `path#k` in its text, which keys its comments, and `signature` gives the parameter types that tell the methods of one generic function apart.
A method whose body is a function right under its parameters is refused: that term has one parameter more ([[Generic Functions and Structs]] §3), and only the text still shows the difference.

**Abstract types** (B-115): `abstract` becomes `Item::Abstract`, a nominal entity whose one member is a record of `Kind::Abstract`. A struct's parent is the declared type of its layout. `SKind::Below(P)` is the built-in `Below` applied to `P` ([[well_formed]]).

**Type parameters of a `struct`** (B-126) are in scope in its parent and its fields. A `match` may name the applied type, `match d :: Dual(Float64)`; the names of its cases come from its head.
