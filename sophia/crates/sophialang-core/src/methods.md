#implementation

> Multiple dispatch: which methods of a table a call can reach, whether a new method can change that, and what a run can see of a method's types. Source: `methods.rs`.
>
> Sources: [[SP-006 Open method tables versus content addressing]]; [[SP-016 Dispatch on type arguments that are erased]]; [[Dispatch Invalidation]] (E-3, the rule's measurement); SR-59. code: [[dispatch]] (the store's facts), [[sophialang_eval]] (runs by it), `sophia-ingest`'s [[invalidation]]

- **`Ty`, `Lattice`** (from the store, 2026-12-27, B-131): a signature type and the small nominal hierarchy. `overlap` errs towards yes, `subtype` says yes only when sure. A type read from stored tokens may nest 64 deep.
- **`reaches`, `may_change`:** the two halves of the rule, pure functions. "Strictly more specific" means `subtype` one way and not the other, so equivalent signatures written differently never shadow each other.
- **`parameters`:** a method takes as many arguments as its body names, that is its leading lambdas, each with its type from the signature. So `method f(x::Int64)::(Int64 --> Int64)` takes one and gives a function. A body `y -> …` directly under the parameters is the same term as a second parameter, and counts as one. The front end's `signature` is this too.
- **`keeps`** says which type arguments a value shows. The built-in `Vector` and `Matrix` keep their one.
- **`method_type`** reads a stored method's declared type. A run sees `Any`, a built-in type, a `data`, a struct, a shorthand for one of these, and a type parameter: `f({A::Type}, x::A, y::A)` takes two values of one type.
- **`keeps`:** a run also sees the type arguments that a `data` keeps (SP-016, option 3): each constructor takes it as `(A::Type)`, or writes it out (`ints :: Array(Int64)`). Then `Array(Float64)`, `Array(Array(A))` and `Array(A)` twice can be asked for. Only the outermost type has to keep its argument: `Array(List(Int64))` is seen, though a `List` erases. Of an argument that is erased, `List(A)` with an `A` that is named nowhere else asks for nothing.
- **`constructed`:** what a value says of its own type, from its constructor's type.
- **Type arguments are compared exactly,** as in Julia: an `Array(Int64)` is no `Array(Any)`. `Ty::Applied` holds them. `Ty::Param` is a parameter that is named more than once; one that is named once is written as "not said".
- **A value within a type argument,** `x` in `f({A::Type}, x::A, xs::Array(A))`, is `Ty::Within`: the array says what `A` is, and an `Array(Any)` takes every `x`, as in Julia.
- **Abstract types and bounds** (B-115, [[Abstract Types]] §5): `Lattice::declare` says that a type is abstract, and its parent, which may name the type's own arguments (`Array(A)` within `AbstractArray(A)`). A parameter of an abstract type takes the types within it, and `Ty::Where` gives type parameters a bound. So far only the rule: no definition declares an abstract type yet.

## The rule for sophialang's signatures (`signatures.rs`)

`overlap`, `subtype` and `meet` are one small solver. Each parameter is a variable for the type of the value given to it: `x::Shape` is one below `Shape`, `x::T, y::T` the same one twice, and `x::T` beside `xs::Array(T)` one below `T`.
- **In common** (`meet`): both signatures' variables are made equal, bounds are followed up through the parents, and what is left is written down again. A type is never its own argument, so that has no solution.
- **Within** (`subtype`): the same, but the first signature's variables stand for every type below their bounds.
- **One way to write each signature** (`canonical`): a type parameter with a bound that no other place names is that bound, one bounded by a concrete type is this type, and the rest are numbered as they come. Methods and `meet` are compared in this form.
- **Too wide** (`Meet::wide`): of `x::Int64` and an `x` within an open `A`, `A` is `Int64` or a type above it, which no signature says. `ambiguous` therefore asks `subtype`, and reports such a pair unless one method is within the other. A third method cannot settle it.
- Steps and depth are limited, since a signature is data from any client. At the limit, `overlap` says yes, `subtype` no.

Types that only Julia's facts have (unions, `Vararg`, `Type{…}`) stay with the older rule in `methods.rs`.

## What a run cannot see

- **What it cannot see** becomes `Ty::Unknown`, with the reason: `List(Int64)` where `List` erases, a function type, a type that is computed, a number as a type argument. `Unknown` overlaps everything and covers nothing, so such a method is reached whenever its other parameters fit, and a caller must then stop.

- **A bound on an erased type that no argument shows,** as in `f({T<:Real})`: refused. `zero(T<:Float64)` is compared: such an argument is the type itself (`Ty::type_itself`), which is within `Type`. A parameter `T::Type` without a bound asks for any type, and does not look which.

## Where parents and bounds come from

- **A bound** is the type `Below(Real)` of a type parameter, and `method_type` reads it. **A parent** is `Below(P)` at the end of a type's declared type (`declared`, [[definition]]); that of the built-in numbers is in [[well_formed]] (`builtin_parent`): `Int64` and `UInt64` in `Integer`, `Float64` in `AbstractFloat`, both in `Real`, and that in `Number`.
- **`Lattice::declare_from`** reads what is known of the types a signature names, and of those above them. It gives back the structs and abstract types it read: they can get another parent, so what is concluded from them depends on them. A `data` cannot: with another parent it is another type.
- A type that is not there counts as abstract: it may be anything.

Tests: `signatures.rs` (two signatures with parents, arguments and bounds, against a count of all calls of a small world by trying every meaning of the type parameters: overlap, subtyping, the meet, the one way to write each, and that a pair that is not ambiguous has one winner); `rule_tests` (Julia's types); `sophialang-eval/tests/dispatch.rs` (random tables against a count by hand); the store's and `sophia-ingest`'s.
