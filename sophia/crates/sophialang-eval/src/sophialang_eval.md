#implementation

> `sophialang-eval`: runs closed sophialang terms and `test` definitions. Source: `sophialang_eval.rs` (what callers see), `code.rs` (definitions as nodes), `machine.rs` (the machine), `ops.rs` (the operators), `dispatch.rs` (the methods of generic functions).
>
> Sources: [[SPEC-003 Sophialang Core v0]] §7 (call by value over the erased term); [[Backlog Sophialang]] B-127 and B-131. code: `sophialang-core`.

**What runs:** functions, `data` and its constructors, structs, `match` (on a `data`, a struct or a `Bool`), `let`, recursion alone and in groups, constants, generic functions, and the operators below, and the primitives of [[prims]]. **Vectors** ([[Array Values]]): `[a, b]` is `vect(a, b)`, `T[a]` and `v[i]` are `getindex`, and `length`. These three mean this for their own operands (vectors, and a type before `[`); other operands go to the methods of the world. A literal's element type is the one type of all its elements, and `[]` is of `Any`; `T[…]` says `T`. An index is a `std.index.Index`, never an integer. **Matrices:** `reshape(v, m, n)`, `m[i, j]`, `size(m, d)`, `length` and `==`. A matrix shares its vector's elements, column by column, and takes one value more; it is shown as the `reshape` that makes it. `map` is such a function with no meaning of its own yet (B-123). **What does not yet,** and says so: a `@prim` without a stated meaning, relations and rules. There are no effects in the core, so this slice decides nothing of B-114.

- **Strict, left to right.** `f(a, b)` runs `f`, then `a`, applies, then `b`, applies. In a language without effects the difference to "all arguments first" shows only when something does not end.
- **Erased means not run.** An argument with usage 0 is never computed. The declared type decides which these are: for a constructor its type, for a function its signature. (The text form stores a parameter's usage in the signature only, not on the function term. The well-formedness checks ([[well_formed]]) compare them.) Using an erased value is an error.
- **`@unsafe(aspect, t)`** runs `t` as written.
- **Each constant is computed once per run.** One that needs its own value is an error.
- **No types are checked.** A `match` compares the value's data type with the one written, and operators refuse operands of different types, so a wrong program stops with a reason.

## Primitives

`@prim(name)` is a function of as many arguments as [[prims]] gives it, and may be applied to some of them. The machine calls `prims::apply`; integers are two `Int64` or two `UInt64`, and the result has their type. Other operands stop the run with `` `name` does not take … ``. A name in `UNSTATED`, or in neither list, cannot be run yet. A comparison that is a test's outermost operation reports its sides, like an operator.

**A changed meaning needs a new `VERSION`,** or kept test results would be reused. `tests/prims.rs` holds a digest of the table (names, types, meanings and the results on fixed operands) beside the version.

## Generic functions (B-131)

`eval_in` and `test_in` take a `World`, which gives the methods of a generic function; `eval` and `run_test` have none. The interpreter reads nothing else that can change, and says what it read (`Trace`): each different call once, with its caller, the types of its arguments and the methods reached; the generic functions the world does not have; the structs whose layout it used, and the structs and abstract types above the types of its arguments.

- **A call is one application:** in `area(a, b)` all arguments run first, from left to right, then the method is chosen by all of them. `area(a)(b)` is a call with one argument, and then another call.
- **The type of a value** is its `data`, its struct or its built-in type, with the type arguments that its constructor keeps: `Array.empty(Float64)` with `empty :: (A::Type) --> Array(A)` is an `Array(Float64)`, and `List.nil(Float64)` with `{A::Type}` is a `List` of something. Types count as `Type`, functions as functions. A struct's name alone is a type, and can be called.
- **The method** is the one that [[sophia/crates/sophialang-core/src/methods|methods]] says is reached. None, or several with none more specific, stops the call. So does a method whose signature names what a run cannot see, or a method that asks for a type an argument does not say, even when another one would take the arguments ([[SP-016 Dispatch on type arguments that are erased]]). None of these results is settled: another world may differ. Messages use the names that `Definitions::name` gives.
- **Erased arguments:** `{A::Type}` is an argument like the others, written in the call. It is not computed, and it can be passed on. An erased argument that is not known to be a type cannot be given to a generic function.
- **The table's size does not count as steps.** A method that is never reached changes neither the result nor the number of steps, so it cannot invalidate a kept result.
- **Operators** use their own meaning first, and a method for other operands. `==` and `!=` on a `data` compare its structure; a method for them stops the call with "cannot be run yet", since it would have to hold inside other values too.

## Types as values (B-131, slice c)

A type that is not erased is a value: `Int64`, `Array(List(Int64))` (`types.rs`). Each different one is kept once and has a number, so comparing two is one step, whatever their size. A function type, and a type that was erased before it got there, is "not known". `==` compares the types that values keep; whether two values with a type that is not known are equal stops with an error. Dispatch looks at no more than 1000 names of a type and 50 levels; what is beyond counts as not known.

## Bounds

`Limits`: steps, depth (results waited for; a tail call adds none), and values made. The machine has its own stack, definitions are compiled with a work list, and values live in tables dropped as a whole, so neither deep recursion nor a deep value nor a deep term can overflow the thread's stack. Nothing is freed during a run: this is an interpreter for tests, not the runtime.

Every run starts from nothing, so the number of steps does not depend on what ran before. Kept results ([[test_results]]) need that, and `VERSION` stands for the interpreter in their key.

## The operators

Both operands must have the same type, one of those listed. The meaning is Julia's. The primitives are compared with real Julia ([[prim_oracle]]); the operators have not been themselves.

| | `Int64`, `UInt64` | `Float64` | others |
|---|---|---|---|
| `+` `-` `*` | wrap around | IEEE 754, to nearest | — |
| `/` | both converted to `Float64`, then divided | IEEE 754 | — |
| `==` `!=` | by value | IEEE 754: NaN differs from itself, `0.0 == -0.0` | `Bool`, `Char`, `String`; a `data` by structure, without erased fields |
| `<` `<=` `>` `>=` | by value | false with a NaN | `Bool` (`false < true`), `Char` and `String` by code point |

Functions and types cannot be compared.

Tests: `tests/eval.rs`. Among them random programs of arithmetic, bindings and branches against the value Rust gives, and recursion 100 000 deep on a 256 KiB stack.

**Structs with type parameters** (B-126): the constructor takes the types before the fields. A value keeps those that are not erased, so `Dual(Float64, 1.0, 2.0)` is of type `Dual(Float64)` for dispatch. `Dual(Float64)` alone is the type, and `Tag(Int64)()` the value of a struct without fields.
