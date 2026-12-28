#open-problem

> **Status: solved 2026-12-27 (B-131, slice c). Daniel chose option 3:** each type says whether it keeps its type argument, and a method may name only those that are kept. Found 2026-12-27 while designing dispatch in the interpreter (B-131). Related: [[SP-006 Open method tables versus content addressing]], [[SPEC-002 Sophialang Principles]] §4, [[SPEC-003 Sophialang Core v0]] §7, [[Generic Functions and Structs]], SR-59, SR-78.

**Problem.** A call picks its method by the types of its arguments. In `sophia/lang` a type argument is erased:

```julia
data List :: Type --> Type
    nil :: {A::Type} --> List(A)
    cons :: {A::Type} --> A --> List(A) --> List(A)
end
```

The braces say usage 0: the program does not keep `A` when it runs. So a value of `List(Int64)` knows that it is a `List` and not of what. A method for `List(Int64)` cannot be told from one for `List(Float64)`, and a single method for `List(Int64)` would also take a `List(Float64)` and compute something wrong without a word.

**An empty container shows that looking inside is no way out.** `List.nil(Int64)` and `List.nil(Float64)` are the same value at run time.

## How Lenticulum uses it

From `LenticulumCore` at `cf39398` (`lib/LenticulumCore.jl/src`):

1. **The element type picks the algorithm** (`small_cholesky.jl`). For matrices of `Float32` or `Float64` a hand-written routine runs, for all others (dual numbers, for example) the general one:
   ```julia
   function _small_isposdef(A::Matrix{T}) where {T<:_SmallFloat}   # Union{Float32,Float64}
   _small_isposdef(A) = isposdef(Symmetric(A))
   ```
   `_small_cholesky`, `_chol`, `_symmetric_solve` and `_precision_factor` are written the same way.
2. **The element type of a container that may be empty** (`extended_gaussian.jl`):
   ```julia
   _eig_tol(λ) = isempty(λ) ? zero(float(eltype(λ))) : …
   ```
   `eltype` has to answer without an element. A `Float32` model must not turn into `Float64` here.
3. **A value as a type argument** (`energy.jl`), picked while the program runs:
   ```julia
   _energy_at(u, f, x, a, y, ps, offs, st, ::Val{:ps}) = …
   _energy_at(u, f, x, a, y, ps, offs, st, ::Val{:x}) = …
   # called with Val(wrt)
   ```
   Where `wrt` is only known at run time, no checker can pick the method. In sophialang a `match` on a `data` with three constructors says the same.

Most methods need less: `_energy_vector(r::Number)`, `(r::AbstractArray)` and `(r::GradedEnergy)` differ in the type itself, which a run sees today. (They still need abstract types, B-115.)

## Option 1: values keep their type arguments

- **Content ids:** what a definition erases is part of its id. Changing `{A::Type}` to a kept argument gives `List` a new id, and everything that mentions it. Before the freeze (B-122) that costs nothing.
- **Functions:** a function that builds a `List(A)` must have `A` at hand, so it cannot erase it either. This spreads to generic code: `map`, `append` and `reverse` take a type when they run. The erasure rule (B-129) finds each place that forgets it.
- **Memory:** one word for each object made by such a constructor. For an array that is one word in all, as in Julia; for a linked list one for each cell. A compiler that makes a version for each type, as Julia does, needs to pass nothing.
- **Values from the store:** a stored term writes its type arguments today, so nothing is missing there.
- **Meaning:** as in Julia. The method depends on the value, also through `Any`.
- **Price in work:** the interpreter must hold types as values and compare them. Today a type at run time is an empty mark.

## Option 2: the type checker picks the method

- **Content ids, memory:** unchanged.
- **Where the type is not known** there is no answer: a value of `Any`, a call inside a function that is generic in `A`, example 3. Such a call must be refused, or fall back to the general method, and then `f(x)` and `g(x) = f(x)` can run different methods for one `x`. Julia never does that.
- **What a program means would depend on the checker.** SR-78 says the opposite: checkers are optional and may not change the meaning. This option needs a mandatory checker, or a second form of call that names its method.
- It is overloading, as in C++ or Rust's traits, not multiple dispatch (SR-59).

## Option 3: each type says whether it keeps its argument

Option 1, but by choice of the type's author. The text and the core have it already: `{A::Type}` is erased, `(A::Type)` is kept.

```julia
data Array :: Type --> Type          # example only
    empty :: (A::Type) --> Array(A)  # kept: methods may ask for Array(Float64)
```

- **A method may name a type argument only if the type keeps it.** `sophia build` and the interpreter refuse all others, so nothing goes wrong silently.
- The price of option 1 is paid only by the types that want it. Arrays do: one word each. A `List` or an `Option` need not.
- No id changes, and no new syntax.
- **Its own price:** a type's author must decide in advance, and changing it later changes ids. A beginner can wonder why a method on `List(Int64)` is refused, so the message must say which type to change.

## Recommendation

**Option 3,** with option 2 as a speed-up only: where the types are known exactly, a compiler picks the method before the program runs, and it is always the method that the run would have picked ([[SPEC-002 Sophialang Principles]] §4, static dispatch). It keeps Julia's meaning, costs numerical code one word for each array, and changes nothing that exists.

## Built

- **A type keeps an argument** when each of its constructors takes it as `(A::Type)` or writes it out ([[sophia/crates/sophialang-core/src/methods|methods]], `keeps`). A method may then name it: `Array(Float64)`, `Array(Array(A))`, or one `A` in several places, as in `join({A::Type}, xs::Array(A), ys::Array(A))`.
- **The interpreter holds types as values** ([[sophialang_eval]]), so an empty array says of what it is.
- **`sophia build` refuses** a method that names an erased argument, and says which type to change. The interpreter stops at such a method in a store that was built otherwise.
- **A kept type is computed,** so what it is made of cannot be erased: `Array.empty(List(A))` needs an `A` that is not erased ([[well_formed]]).
- No content id changed.
- **Written shorter since 2026-12-28** (B-126): `data Array(A::Type)` keeps its argument and `data List({A::Type})` erases it, with the constructors written without it. A `struct` has the same list: `struct Dual(T<:Real)`.

## How much of Lenticulum needs it

Counted from syntax on `LenticulumCore` at `cf39398` ([[julia_lowering]]): of 484 methods, **85 ask for a type argument**, and 54 of these are one of several methods, where it can decide the choice. A method can be in more than one row.

| methods | asks for | sophialang |
|---|---|---|
| 33 | a bound, as in `where {T<:_SmallFloat}` | needs abstract types (B-115) |
| 37 | a type written out, most of them a bound too (`AbstractArray{<:Number}`) | runs, without the bound |
| 27 | one variable in two places (`RowQR{T}`, `AbstractVector{T}`) | runs |
| 17 | a type as an argument (`::Type{T}`) | open: a method cannot ask *which* type it is given |
| 3 | a value (`Val{:ps}`) | a `match` on a `data` |
| 2 | a tuple's types | with tuples |

Apart from these, 70 methods name a `Vector` or a `Matrix`. In Julia that is one type with the number of dimensions as an argument. In sophialang they are two types, or a type that keeps a number, which a method cannot name yet.

**Corrected 2026-12-27:** a type parameter used for a value and as a type argument too, `f({A::Type}, x::A, xs::Array(A))`, was read as "`x` has exactly the type `A`". With `1` and an `Array(Any)` a wider method was then chosen without a word. Now `x` is within `A`, as in Julia ([[sophia/crates/sophialang-core/src/methods|methods]]). One of `LenticulumCore`'s methods has this form.

**Still open**
- **A method for one type as an argument:** `zero(::Type{Float64})`. A parameter `A::Type` takes every type.
- **A number as a type argument** (`Vec(Float64, 3)`): kept values say it, dispatch does not look at it.
- **Speed:** what passing types costs the interpreter was not measured.
