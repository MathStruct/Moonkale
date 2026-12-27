#implementation

> Multiple dispatch: which methods of a table a call can reach, whether a new method can change that, and what a run can see of a method's types. Source: `methods.rs`.
>
> Sources: [[SP-006 Open method tables versus content addressing]]; [[SP-016 Dispatch on type arguments that are erased]]; [[Dispatch Invalidation]] (E-3, the rule's measurement); SR-59. code: [[dispatch]] (the store's facts), [[sophialang_eval]] (runs by it), `sophia-ingest`'s [[invalidation]]

- **`Ty`, `Lattice`** (from the store, 2026-12-27, B-131): a signature type and the small nominal hierarchy. `overlap` errs towards yes, `subtype` says yes only when sure. A type read from stored tokens may nest 64 deep.
- **`reaches`, `may_change`:** the two halves of the rule, pure functions. "Strictly more specific" means `subtype` one way and not the other, so equivalent signatures written differently never shadow each other.
- **`parameters`:** a method takes as many arguments as its body names, that is its leading lambdas, each with its type from the signature. So `method f(x::Int64)::(Int64 --> Int64)` takes one and gives a function. A body `y -> …` directly under the parameters is the same term as a second parameter, and counts as one. The front end's `signature` is this too.
- **`method_type`** reads a stored method's declared type. A run sees `Any`, a built-in type, a `data`, a struct, a shorthand for one of these, and a type parameter: `f({A::Type}, x::A, y::A)` takes two values of one type.
- **`keeps`:** a run also sees the type arguments that a `data` keeps (SP-016, option 3): each constructor takes it as `(A::Type)`, or writes it out (`ints :: Array(Int64)`). Then `Array(Float64)`, `Array(Array(A))` and `Array(A)` twice can be asked for. Only the outermost type has to keep its argument: `Array(List(Int64))` is seen, though a `List` erases. Of an argument that is erased, `List(A)` with an `A` that is named nowhere else asks for nothing.
- **`constructed`:** what a value says of its own type, from its constructor's type.
- **Type arguments are compared exactly,** as in Julia: an `Array(Int64)` is no `Array(Any)`. `Ty::Applied` holds them. `Ty::Param` is a parameter that is named more than once; one that is named once is written as "not said". `Lattice::meet` gives what two signatures both take, by unification, and `sophia build` finds ambiguous methods with it (`ambiguous`).
- **A value within a type argument,** `x` in `f({A::Type}, x::A, xs::Array(A))`, is `Ty::Within`: the array says what `A` is, and an `Array(Any)` takes every `x`, as in Julia. Against a method with `x::Int64`, `A` is `Int64` or `Any`. No signature says that, so `meet` gives a wider one, and `sophia build` reports such a pair as ambiguous unless one method is within the other. A third method cannot settle it.
- **What it cannot see** becomes `Ty::Unknown`, with the reason: `List(Int64)` where `List` erases, a function type, a type that is computed, a number as a type argument. `Unknown` overlaps everything and covers nothing, so such a method is reached whenever its other parameters fit, and a caller must then stop.

Every named type is concrete (`insert_concrete`) until there are abstract types (B-115).

Tests: `rule_tests` (types with arguments against every pair of types of a small world: subtyping of calls, overlap, the meet, and that a pair that is not ambiguous has one winner); `sophialang-eval/tests/dispatch.rs` (random tables against a count by hand); the store's and `sophia-ingest`'s.
