#design

> **Accepted (orchestrator, 2026-12-28).** Proposed by Claude (a worker session). Steps of §6: all three are built; the rung after them is at the end of [[The Ladder to Lenticulum]]. The next rung of [[The Ladder to Lenticulum]]: an array value in sophialang with `length` and `getindex`, so that `logdet` runs on a real diagonal.
>
> Sources: [[SPEC-003 Sophialang Core v0]] §2, §7; [[Abstract Types]]; [[SP-016 Dispatch on type arguments that are erased]]; [[Generic Functions and Structs]]; Julia 1.13.4 (the behaviour below was run on it). code: [[sophialang_eval]] (`code.rs`, `machine.rs`), [[sophia/crates/sophialang-core/src/methods|methods]] (`keeps`), [[sophialang_syntax]].

```julia
function logdet_from(d::Vector(Float64), k::Int64, s::Float64)::Float64
    match k < length(d) :: Bool
        true => logdet_from(d, k + 1, s + log(d[Index.offset(k)]))
        false => 2.0 * s
    end
end

test logdet_of_three = logdet_from([1.0, 2.0, 3.0], 0, 0.0) == 3.58351893845611   # Julia's value
```

## What Lenticulum writes

Counted on `LenticulumCore.jl/src` at `ee648fc` with Julia's own parser (`Meta.parseall`, docstrings left out):

| count | form |
|---|---|
| 159 / 66 | `a[i, j]` / `v[i]` |
| 92 / 91 | `size` / `length` |
| 28 | `map` |
| 16 / 6 | `zeros` / `fill` |
| 8 | a typed literal `T[…]` |
| 7 | an untyped literal `[a, b]` |

Matrices are as common as vectors, so the forms chosen now must extend to them. Literals are rare: arrays are mostly made by functions, which come later.

## 1. The type: `Vector(A)`

- A new built-in type name, `Vector`, with Julia's meaning. It is nominal like `Int64`, so `Vector(Float64)` is an ordinary application, and **no new term and no new encoding**.
- It **keeps** its argument (SP-016, option 3): a value says of what it is, also when empty, and a method may ask for `Vector(Float64)`.
- **`Matrix(A)`** follows as a second name, column-major, with `m[i, j]` as `getindex(m, i, j)`. Nothing of `Vector` changes.
- **`Array(A, N)`** needs numbers as type arguments that dispatch can read, which SP-016 leaves open. When it comes, `Array(A, 1)` with a written `1` is elaborated *to* `Vector(A)`, the same term, so no id changes. `Vector` stays a name of its own.
- **Abstract types:** `Vector(A)` is concrete. Julia has `Vector{T} <: AbstractVector{T}` = `AbstractArray{T,1}`. A built-in has no declaration of its own to name a parent in, so the program's table has to say it, once the abstract names it refers to exist (as `std.index.Index` is known by id). Not part of this rung; to settle with the sophia session.

## 2. Literals

`[1.0, 2.0, 3.0]`, the same in the julia and the rust profile. It is **an application of a new built-in function `vect`** (Julia's `Base.vect`) to its elements.

**The element type is that of the elements, when the program runs:**

| literal | sophialang | Julia |
|---|---|---|
| `[1.0, 2.0]`, `[1, 2]` | `Vector(Float64)`, `Vector(Int64)` | the same |
| `[]` | `Vector(Any)` | `Any[]` |
| `[1, 2.0]` | **error**: an `Int64` and a `Float64` | `Float64[1.0, 2.0]` (promotes) |
| `[1, "a"]`, `[log, sqrt]` | **error**; write `Any[…]` | `Vector{Any}`, `Vector{Function}` |

The rule: all elements have one type that the run knows completely; otherwise the run stops. **A program may be refused that Julia accepts, but never gets another value** (as in [[Abstract Types]] §5). Promotion can be added later without changing any accepted program.

**The typed form `Float64[1.0, 2.0]`** is Julia's, and in Julia it is the same operation as indexing: `getindex(Float64, 1.0, 2.0)`. Sophialang does the same, so it needs nothing of its own: `getindex` with a type first makes a vector. An element not of that type is an error (Julia converts `Float64[1, 2]`; sophialang has no conversion). `Float64[]`, `Any[1, 2.0]`.

**A type that a run does not see whole.** `List` erases its argument ([[SP-016 Dispatch on type arguments that are erased]]), so `[List.nil(Int64)]` cannot say what it is of, and a function has no type to name. The untyped literal is refused, with a message that names both ways out. The typed form `List(Int64)[List.nil(Int64)]` is accepted when nothing a run sees in an element differs from the written type, and the vector says the written type. A method chosen by it is the one for what the program says. A program that says wrongly, such as a list of floats written as `List(Int64)`, is not caught by a run; it is no different from giving a constructor a wrong type argument today, and the checker's business. An erased `T` in `T[…]` is a fault of the definition.

**Abstract element types** ([[Abstract Types]]): `Real[1, 2.0]` is Julia's `Vector{Real}`. Since 2026-12-28 an element may be of a type *within* the written one: `Real[1, 2.0]`, `Shape[Circle(1.0), Square(2.0)]`. The run asks the code that chooses methods (`Lattice`), and a kept test result names the types it asked about. Without the type, `[1, 2.0]` stays an error. Below the element nothing gives way: `Vector(Real)[[1]]` is refused.

**Ruled out:**
- *The type of the first element:* `[1, 2.0]` would silently mean something else than in Julia.
- *The checker:* checkers are optional and may not change meaning (SR-78), so what a value is cannot depend on one.
- *Only the typed form:* it would refuse `[1.0, 2.0]`, the most ordinary Julia there is.

## 3. In the store

- `[a, b]` is `App(Nominal(vect), [a, b])`; `v[i]` is `App(Nominal(getindex), [v, i])`; `T[a]` is the same with `T` first. The literal and `[…]` always mean the built-ins, whatever a namespace calls `getindex`.
- **No existing content id changes:** only new built-in names (`Vector` in `identity.types`, `vect` in `identity.functions`). Every `sophialang.toml` has to list them, or the build refuses it. A user's own `Vector` or `vect` still wins by name.
- One node per element plus one. A literal is bounded by the parser's node limit, like any expression.
- `[` indexes only when it touches what is before it, as in Julia (`v [1]` is an error there too). The printer writes `v[i]`, `T[a, b]` and `[a, b]` back.

## 4. Operations

- **`getindex(v, i)`, `v[i]`:** `i` is an `Index` ([[sophialang_eval]] learns its id, which moves from the syntax crate to the core). `v[@index(1)]` is the first element.
- **Out of range** stops the run, naming the length and the position, as Julia's `BoundsError`.
- **`v[1]` with an `Int64` is an error** that says to write `v[@index(1)]`. A Julia reader means the first element; the literal `1` is the same number in every profile, while the rust profile counts from 0. So it is refused and never guessed (B-042).
- **`length(v)`** is an `Int64`.
- **`==`** compares elementwise (`[NaN] != [NaN]`, as in Julia). Vectors of two element types are an error, where Julia says `[1, 2] == [1.0, 2.0]`.
- **Methods:** these are generic functions (B-123 step d). The built-in meaning comes first, for its own operands; other operands go to the methods of the world. A method that takes what the built-in takes, such as `getindex(v::Vector(Float64), i::Index)`, would never run; `sophia build` and a save refuse it.
- **Values are immutable.** `setindex!` waits for the decision on effects (B-114).
- **Limits:** every element counts against `Limits::values`; making a vector takes a step per element.

## 5. Later, not built

- **`push`:** Julia's `push!` mutates. Without B-114 only a copy (`vcat`) is possible, which makes building element by element quadratic.
- **`map(f, v)`:** runs with what is here, but the element type of an empty result is not known without inference.
- **Loops:** tail recursion runs today.
- **`size`, `zeros`, `fill`, matrices:** the next rungs.

## 6. Order of building

1. **Interpreter and text:** `vect`, `Vector`, `getindex`, `length`, `==`, the parser and printer, well-formedness (an erased `T` given to `getindex` is used, not erased). Interpreter VERSION `9`.
2. **`sophia build`, the editor's text, the checker:** `Vector(A)` for a literal whose elements have the type `A`, `A` for `getindex`, `Int64` for `length`; otherwise *not decided*.
3. **`logdet`** in `sophia/lang`, on a `SmallCholesky` whose factor is its diagonal for now, against Julia's value.

**Files others work on:** `keeps` in `methods.rs` (the sophia session) has to say that `Vector` keeps its argument, one line; the refusal in §4 belongs to `builtin_methods.rs` (B-123).

## Related

[[The Ladder to Lenticulum]] · [[Abstract Types]] · [[Generic Functions and Structs]] · [[SPEC-012 Sophialang Source Files]]
