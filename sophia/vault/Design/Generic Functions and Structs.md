#design

> **A proposal by Claude (Sophia), 2026-12-26, for B-123.** The orchestrator accepted §4, §5 and the order of §6 on 2026-12-26; of the surface syntax (§2), **Daniel chose `generic` and `method` on 2026-12-27** (choice 1, A). Choice 2, how a struct is taken apart, Daniel has not answered: the `match` by position is our default, which Daniel may still change. **Steps a to d are built** (below; 2026-12-27 and 28).
>
> Sources: [[SPEC-002 Sophialang Principles]] §4; [[SPEC-003 Sophialang Core v0]] §1, §3, §6; [[SPEC-005 Rendering Profiles]] §7; [[SPEC-012 Sophialang Source Files]] §5; [[SP-006 Open method tables versus content addressing]]; SR-29, SR-59. code: `crates/sophialang-syntax` (`parser.rs`, `elab.rs`), `crates/sophia-build`, `crates/sophia-store/src/source_build.rs`.

## 1. What it adds, and what it leaves alone

| thing | in the store | exists already |
|---|---|---|
| generic function | nominal entity `generic`, id from its full name; its methods are the members of its relation | the entity, the relation, `MethodOf` |
| method | a content record of kind `method` (signature and body), no name of its own | yes: a `function` is one today |
| struct | nominal entity `struct`, id from its full name; one `layout` record is its member | `layout` records, relations |

**No core term, encoding or normaliser version changes**, so no existing id changes. A plain `function f(…)` stays what it is: one named definition that callers refer to by content. Every form below is an error today, so no existing text changes its meaning.

`struct`, `generic` and `method` are words only **where a definition starts**, as `namespace` is in a file. A variable may still be called `method`.

## 2. The text (§2.1 decided 2026-12-27; §2.2 our default)

A struct, in the `julia` and `rust` profiles:

```julia
struct Circle
    r::Float64
end
```
```rust
struct Circle {
    r: Float64,
}
```

### 2.1 Choice 1: how a generic and its methods are written

**A. Own words** (chosen by Daniel): `generic` declares, `method` adds.

`shapes.sph`:
```julia
namespace geo

struct Circle
    r::Float64
end

struct Square
    side::Float64
end

generic area

method area(c::Circle)::Float64
    match c :: Circle
        Circle(r) => 3.141592653589793 * r * r
    end
end

method area(s::Square)::Float64
    match s :: Square
        Square(a) => a * a
    end
end
```

`triangle.sph`, a method added from another file:
```julia
namespace geo

struct Triangle
    base::Float64
    height::Float64
end

method area(t::Triangle)::Float64
    match t :: Triangle
        Triangle(b, h) => 0.5 * b * h
    end
end

function total(c::Circle, t::Triangle)::Float64
    area(c) + area(t)
end

test unit_square = area(Square(1.0)) == 1.0
```

`rust` profile: `generic area;` and `method area(c: Circle) -> Float64 { … }`.

**B. Julia's way:** `function area end` declares, and every `function area(…)` whose name is so declared is a method. No new words, and it reads as Julia (SR-29). The price: what `function area(…)` means depends on a declaration that may sit in another file or already in the store, and the reader cannot tell from the item. In the `rust` profile: `fn area;`.

```julia
function area end

function area(c::Circle)::Float64
    …
end
```

In both, a method of a generic of another namespace is named by its path: `method shapes.area(…)` (B: `function shapes.area(…)`).

### 2.2 Choice 2: how a struct is taken apart

Fields are hashed and keep their order, so a struct is read with a `match` of one case, which the core has today.

**A. Positional** (our default, the form `data` has now): `Circle(r) => …`.

**B. Also by field, `c.r`:** shorter and what Julia writes, but the core has no projection: it needs either a new term, or a type-directed rewrite to the `match` once there is a checker (B-038). I would add `c.r` then, as sugar, and not now.

## 3. Calls

`area(x)` is `App(Nominal(area), [x])` (SPEC-003 §2): the call names the generic, never a method. `Circle(1.0)` is `App(Nominal(Circle), [1.0])`, a call of the struct's name, as in Julia: the constructor with one argument per field is implicit, and further constructor methods can join later without changing callers. `Circle` in a type is `Nominal(Circle)`.

Which of `area`'s methods runs is not stored: it is a derived fact about a world (SPEC-002 §4, B-039).

## 4. Ids and edits

- **Generic and struct:** `nominal_id` from language, kind and the full name (SPEC-012 §5), as relations. A rename gives a new id until the freeze.
- **Method:** the content id of signature and body. Binder names do not count.
- **A method is addressed as (generic, signature),** the signature being the parameter types in order, as compared by the core terms. One method per signature.
- **Editing a method's body** gives that method a new id. The relation drops the old member and takes the new one. The generic, the other methods and every caller keep their ids.
- **Changing its parameter types** is removing one method and adding another.
- **Adding a method** changes no id. Facts and test results that depend on dispatch record the relation's version and become stale by signature overlap (SPEC-002 §8, B-039).
- **Recursion:** a method that calls its own generic refers to the nominal id, so there is no recursive group, also across mutually recursive generics.
- **Changing a struct's fields** gives a new layout under the same struct id; callers keep their ids. A `match` or a constructor call with the old number of fields is then an error (§5).

**Editing in Moonkale.** The text of a generic's name is its declaration and its methods, and saving it sets the method set to what it holds, as an accept removes dropped names (SR-155). A text of `method` items alone adds or replaces those methods and removes none.

**A generated namespace file** (SPEC-010) lists a generic's methods after its declaration, whichever namespace wrote them: the store does not record that. Methods added to another namespace's generic are therefore printed with that generic.

## 5. What `sophia build` refuses

1. A `method` whose name is no generic, and a `function` with the name of a generic (the second in A only).
2. A name declared twice, across `generic`, `struct`, `data`, `function` and the rest.
3. Two methods of one generic with the same signature, naming both places.
4. **Ambiguity, in the fragment that exists:** parameter types are a concrete type or `Any`. Two methods of one arity are ambiguous when their signatures meet and neither covers the other (`(Any, Int64)` and `(Int64, Any)`) and no method has the meet (`(Int64, Int64)`). Parameterised and abstract types need subtyping and are left to B-115; until then they are compared as written.
5. A struct with two fields of one name; a constructor call or a `match` case with another number of arguments than the fields.
6. A `method` of a built-in generic (`+`, `length`) with no parameter type defined in the tree. (Julia calls that type piracy.)

Not refused, but listed like holes: a call with an arity no method has.

## 6. Order of building

a. `struct`: parser, elaborator, printers, build, the interface's text. b. `generic` and `method` the same way. c. The checks of §5. d. `std` uses them. Dispatch itself, and running anything, stay B-039 and B-038.

## Left out

Abstract types and `<:`, and type parameters of a `struct` (both built since: [[Abstract Types]]), `mutable`, keyword and default arguments, `where`.

## As built: step a (2026-12-27)

`struct` works in text, through `write_text`, `accept_text`, `export` and `sophia build`, with ids as in §4. Of §5, two names and two fields of one name are refused; the field count of a call or a `match` case is left to the well-formedness checker (B-129). `sophia test` cannot run a struct yet (B-038).

## As built: step b (2026-12-27)

`generic` and `method` work in text, through `write_text`, `create_text`, `accept_text`, `export` and `sophia build`, round-tripping in the `julia` and `rust` profiles, with ids as in §4 and no existing id changed ([[generic_text]]). Of §5, items 1, 2 and 3 are refused. Methods of built-ins came with step d (below); arity (§5, last paragraph) is open. `sophia build` also refuses ambiguity (§5.4) and signatures that a run cannot see ([[SP-016 Dispatch on type arguments that are erased]]); an editor's text does not yet. `sophia test` runs calls ([[test_results]]).

**Step c (2026-12-27).** A save or proposal that would leave two methods with a call that fits both and neither more specific, or a method no call could choose, is refused, by the rule `sophia build` uses (`table_faults` in `sophialang-core`). `sophia build` lists the calls with a number of arguments no method takes (`no method: …`). A method whose body is a function right under its written parameters is refused (`write it as a parameter, or bind the function with let first`), as the term would have one parameter more.

## As built: step d, methods of built-ins (§5.6, 2026-12-28)

`+ - * /`, `< <= > >=`, `getindex`, `length`, `map`, `reshape` and `size` take methods (the last two since 2026-12-28, with matrices). The first use is `std.index`: `Index + Int64` and `Index - Int64`.

**Text.** Like any method, with the operator as the name, the same in both profiles; no `Base.`:

```julia
method +(i::Index, k::Int64)::Index
    shift(i, k)
end
```
```rust
method +(i: Index, k: Int64) -> Index {
    shift(i, k)
}
```

**What is refused** (by `sophia build` and by a save):
- no parameter whose outermost type, after shorthands, is a `data`, a struct or an abstract type of the program (Julia would call that piracy);
- an operator's method with other than two parameters;
- a method of `==` or `!=`: they compare values by structure, also inside other values, and a method would have to hold there too;
- a method of any other built-in (`Int64`, `Any`);
- a `getindex` method that the built-in meaning would always win over: a type as its first parameter, a `Vector` and an `Index`, or a `Matrix` and two ([[Array Values]]);
- duplicates, ambiguity and SP-016, as for every generic function.

An operator keeps its own meaning on its own types; methods are asked only for other operands (the interpreter did this already).

**Where the text is.** A built-in has no declaration and no name. Its method belongs with the first parameter type of the tree (its *home type*), as a method of a generic function belongs with the `generic`:
- the text of that type's name, and the export of its namespace, hold the `data` or `struct` and then these methods, whichever namespace wrote them (the store does not record that);
- a text that declares the type says which of them there are: one it no longer has is removed, also when the `data` changes and so gets a new id;
- a text without the type only adds, and replaces those with the same parameter types;
- the type's text token counts them.

A type with several names has them under its smallest name alone. A type that the text of a namespace no longer declares keeps its methods while the type has a name outside that text. Methods of a `data` that was replaced elsewhere, and so has no name left, stay in the built-in's table and no text shows them.

**Left open.** The type of a call of such a method is undecided for the type checker, as for every generic call. A namespace that has its own `length` (or `map`, `getindex`, `size`, `reshape`) cannot name the built-in: the text of a type there with such a method does not read back.
