#design

> **A proposal by Claude (Sophia), 2026-12-27, for B-115. Steps 1 and 2 of §8 are built (2026-12-28): programs, `sophia build` and the editor have abstract types. The type checker does not know them yet. Structs and `data` have type parameters (§9).** **Daniel decided on 2026-12-27:** abstract types are open (§2, A), and a bound is written in the parameter list (§3, A). The rest are our defaults with their reasons.
>
> Sources: [[SPEC-002 Sophialang Principles]] §1, §4; [[SPEC-003 Sophialang Core v0]] §1; [[Generic Functions and Structs]]; [[SP-006 Open method tables versus content addressing]]; [[SP-016 Dispatch on type arguments that are erased]]; [[Type Taxonomy]] §2; Zappa Nardelli et al., *Julia Subtyping: A Rational Reconstruction*, OOPSLA 2018; SR-29, SR-59, SR-85, SR-161. code: [[sophia/crates/sophialang-core/src/methods|methods]].

**The aim.** A method can ask for "any belief" or "an array of any numbers". Today a parameter is one type or `Any`.

```julia
abstract Belief

struct Dirac <: Belief
    at::Float64
end

generic mean
method mean(b::Dirac)::Float64
    match b :: Dirac
        Dirac(x) => x
    end
end

generic shift
method shift(b::Belief, by::Float64)::Float64
    mean(b) + by
end
```

## 1. What Lenticulum needs

Counted from the signatures at `cf39398`, by pattern matching on the text, so a few may be off.

| | `LenticulumCore` | `Mycelium` |
|---|---|---|
| methods | 484 | 1041 |
| need an abstract type, as a parameter or a bound | **157** | **181** |
| of these, also a union | 29 | 7 |
| a union, with or without an abstract type | 41 | 17 |

- **Abstract types are extended from other packages.** The nine packages declare 30. 49 subtypes sit in another package than their abstract type: 28 of `AbstractLenticulumFactor`, 15 of `AbstractOpenModel`, 6 of others.
- **Two parents are never needed.** Julia has no way to write them, and the packages work without.
- **Type parameters are common:** 200 of 285 structs have some. In sophialang a `struct` and a `data` have them since 2026-12-28 (B-126, §9).
- **Hierarchies are flat:** at most two levels of their own, plus Julia's numbers and arrays.

## 2. Open or closed? (decided: open)

**A. Open** (chosen by Daniel): anyone can add a subtype later, from any namespace, as in Julia.
- A new factor joins without touching the old code. This is what the 49 subtypes above do.
- A `match` over an abstract type is not possible, because its cases are never complete. A method for each type does that work.

**B. Closed:** the abstract type lists its subtypes.
- `match` can be complete, and the checker knows every case.
- Adding a factor means editing the list, in another package. sophialang has this already: it is a `data`.

**Why A:** closed families stay `data`, so a program can have both. With B, Lenticulum's packages could not be written as they are.

## 3. How it is written (decided: in the parameter list)

The declarations are the same in all options, and follow `generic area`:

```julia
abstract Shape
abstract Round <: Shape
abstract AbstractArray :: Type --> Type

struct Circle <: Round
    r::Float64
end

data Array(A::Type) <: AbstractArray(A)
    empty :: Array(A)
end
```

What differs is a **bound**, "a type parameter below `Real`":

**A. In the parameter list, where sophialang's type parameters are today** (chosen by Daniel):
```julia
method total({T<:Real}, xs::AbstractArray(T))::Float64
```

**B. After the signature, as in Julia:**
```julia
method total(xs::AbstractArray(T))::Float64 where {T<:Real}
```

B reads as Julia (SR-29), but it hides an argument. A type parameter is an argument of the call today, `total(Float64, xs)`, and in B nothing in the parameter list says so. B fits only when the type can be left out of the call, `total(xs)`, and something fills it in. That is a question of its own, for the checker, and not decided here.

With A, `{T::Type}` stays as it is for "any type". If calls can leave types out one day, B can be added as another way to write the same thing.

## 4. What it is in the store (our default)

- **An abstract type is a nominal entity,** as a struct is; the kind `abstract` is in SPEC-003 already. Its one member is a content record, of a new kind, with its parameters and its parent.
- **The child names its parent,** as in Julia: a struct in its layout record, a `data` in its declared type. The parent does not list its children. The list is a query.
- **One parent each.** Then two abstract types have either nothing in common, or one is within the other. With several parents, any two could get a common subtype later, and that new type would make old methods ambiguous, far away from both.
- **A bound is a type:** `T<:Real` says `T::Below(Real)`, where `Below` is a new built-in name for "the types within `Real`". The parent of a `data` is the same thing: `Array` gives a `Type <: AbstractArray(A)`. So **no new term and no new encoding are needed**.
- **No existing content id changes.** A struct or `data` that gets a parent gets a new record, as with any other edit.
- **The numbers** get Julia's names as built-ins: `Int64` and `UInt64` within `Integer`, `Float64` within `AbstractFloat`, both within `Real`, and that within `Number`. `Bool` is left out: `true + true` stays an error.

**What a run reads.** The parents are part of what a world says, for structs and abstract types. So:
- **A new subtype** changes no relation but its own. No kept result and no dispatch fact goes stale, and that is right: no recorded call had a value of a type that did not exist.
- **Another parent for an existing struct** moves the struct's own relation. A dispatch fact today names only the generic function. It would have to name the structs and abstract types above its argument types too. Without that it would stay "true" wrongly, so this belongs to the first slice.
- **A new method** for an abstract type makes exactly those calls stale whose argument types are within it. The store's rule for Julia's facts does this already ([[dispatch]]).

## 5. Which method is chosen (our default)

The rule stays: **the method whose signature is strictly within all others that fit.** What grows is "within":

- A value fits `Shape` when its type is within `Shape`, by following parents.
- **Type arguments compare exactly,** as in Julia: an `Array(Int64)` is no `Array(Real)`, but it fits `{T<:Real}, xs::Array(T)`.
- **A parameter that is a value and a type argument too,** `f({T::Type}, x::T, xs::Array(T))`: `x` has to be within the `T` that the array says. With `Array(Any)`, every `x` fits. Built for `Any`, the only type that others are within today.
- **A parameter for values only,** `f({T::Type}, x::T, y::T)`: both have the same type, as Julia's diagonal rule says.

**Ambiguity stays decidable.** With one parent, exact type arguments and bounds, what two signatures have in common is a signature again, or nothing. `sophia build` can compute it, and the user can write the method that settles it. One form is the exception: the mixed parameter above needs "all types *above* `Int64`", which cannot be written. The build then reports the pair, though perhaps no call meets it. One of the 484 methods has this form.

**Fewer rules than Julia's.** Julia also prefers some methods where neither is within the other (`Vararg`, some unions and nested `where`). sophialang calls these ambiguous. So a program may be refused that Julia accepts, but it is not meant to choose another method. Whether that holds is what the comparison with real Julia has to show (step 5 below).

### What would be lost of the methods with a bound

53 methods of `LenticulumCore` have a `<:` in their signature.

| methods | form | with this proposal |
|---|---|---|
| 23 | a bound by an abstract type, a concrete one or `Any` | can be written |
| 30 | a bound by a union, 29 of them `_SmallFloat = Union{Float32,Float64}` | needs unions, step 4 |

**Unions** are therefore worth having, in a small form: a method with `Union(A, B)` stands for one method with `A` and one with `B`, with the same body. All rules above then hold unchanged. Until then `_SmallFloat` is simply `Float64`, since sophialang has no `Float32` yet.

**Traits** (one type in several families, declared afterwards) are not needed by this count. A generic function that gives `true` or `false` for a type does the same, as in Julia.

## 6. A method for one type as an argument

`_log2π(::Type{T}) where {T<:Real}` takes a *type*, not a number. The bound covers it with nothing new:

```julia
generic zero
method zero(T<:Float64)::Float64
    0.0
end
method zero(T<:Int64)::Int64
    0
end
```

Nothing is within `Float64` but `Float64` itself, so this is a method for that one type. All 17 methods of `LenticulumCore` with a `::Type{…}` parameter can be written so, and the 12 of `Mycelium`. What cannot be said is "exactly `Real`, and not `Float64`"; none of them asks for it.

## 7. What the checker does (our default)

- **An argument fits** a parameter `Shape` when its type is within `Shape`. `Any` keeps its meaning.
- **Inside the method,** a value of type `Shape` can be given to a parameter that takes a `Shape`, and to generic functions. It cannot be matched on.
- **The result of a call** of a generic function stays *not decided*, as today. The next step would be: when every method that the call can reach gives a type within `R`, the call has type `R`. A method added later can change that, so such a verdict names the relation it read, as a kept test does (B-111, B-134).

## 8. Order of building

1. **The core** (built, 2026-12-28)**:** `Below`, parents, "within" and the common part of two signatures, in [[sophia/crates/sophialang-core/src/methods|methods]]; the numbers; the inputs of dispatch facts (§4). Tested against every pair of types of a small world, as slice c was.
2. **The text** (built, 2026-12-28)**:** `abstract`, `<:` in `struct`, `data` and parameters, in both profiles, with `sophia build` and the editor. With it, `zero(T<:Float64)`: a type that is itself the argument is compared with its bound. In `{T<:Real}` the type is erased, so a run sees it only through another argument, `x::T`; a method where none shows it is refused. An element of `Shape[…]` may be of any type within `Shape` ([[Array Values]]). Open: when an editor gives a type another parent, the methods that become ambiguous by it are found by the next `sophia build` or by a call, not by that save.
3. **The checker** (§7).
4. **Unions,** as several methods.
5. **Against real Julia:** the same signatures and calls in both, on a committed table; every difference listed. That is what B-115 asks for as a whole.

Type parameters of a `struct` (B-126), which most of Lenticulum's types need, are built between 2 and 3 (§9).

## 9. Notes for the next steps (2026-12-28)

Written by the session that built steps 1 and 2. These are proposals and pointers, except for the first part, which is built.

**Type parameters of a `struct` and a `data` (B-126, built 2026-12-28)**

```julia
struct Dual(T<:Real) <: Real        # keeps T
    value::T
    slope::T
end

data Maybe({A::Type})               # erases A
    none :: Maybe(A)
    some :: A --> Maybe(A)
end

method kind({T<:Real}, x::Dual(T))::Int64 …
method kind(x::Dual(Float64))::Int64 …
```

- **Syntax (Daniel, 2026-12-28):** round brackets. `(T<:Real)` keeps the type with the value, so that a method can ask for it; `({T<:Real})` erases it ([[SP-016 Dispatch on type arguments that are erased]]). Both are written in calls and patterns until arguments are inferred (B-130): `Dual(Float64, 1.5, 2.0)`, `Dual(_, v, s) => …`.
- **The parent** is an expression with the parameters in scope: `struct V(T::Type) <: AbstractArray(T)`.
- **Record of a `struct`:** the declared type of its layout is `(T::Below(Real)) --> Below(P)`, or `… --> Type` without a parent, and the fields stand below those binders. A layout without parameters has the record it had, and its content id.
- **Record of a `data`:** nothing new. The list is a way to write what could be written before: the declared type gets the parameters, and each constructor's type gets the list in front. So `data List({A::Type})` has the content id of `data List :: Type --> Type` with `{A::Type}` in each constructor, and it is printed with the list whichever way it was written. An index that a constructor chooses comes after the list: `data Vec(A::Type) :: Nat --> Type`. Constructors that do not agree on a list print in the long form.
- **`Dual(Float64)`** with exactly the type arguments is the type, and it can still be called with the fields. A struct with parameters and no fields is `Tag(Int64)` as a type and `Tag(Int64)()` as a value.
- **Left open:** a bound in the list is not enforced: `Dual(Bool, …)` runs, and the checker answers *not decided*, as for every abstract type (step 3). The constructor form of SPEC-005 §7, `cons(x::A, xs::List(A)) :: List(A)`, is not read.

**The checker (step 3)**

- It answers *not decided* for every abstract type. `sophialang-check/src/types.rs` is where two types are compared, and it leaves out `Kind::Abstract` on purpose.
- "Within" is already written, `Lattice` in [[sophia/crates/sophialang-core/src/methods|methods]]. The checker should ask that code and not have a second rule.
- A verdict that used a type's parent read that type's record. It has to name it, or a new parent leaves an old verdict standing (B-111).

**Against real Julia (step 5)**

- Differences known now, to list and not to repair: `Bool` is no number (§4); a bound on an erased type that no argument shows is refused; the methods of a set may not be ambiguous, where Julia reports it at the call.

**Waiting for Daniel:** choice 2 of [[Generic Functions and Structs]] (a struct is taken apart by position), and with it `c.r`. Both have a default that works, so nothing stops on them.

**How this was tested:** after the tests pass, the new code is broken on purpose, one place at a time, and each time a test has to fail. Two gaps in the tests of steps 1 and 2 were found that way. New `*.proptest-regressions` files come from it and are not committed.
