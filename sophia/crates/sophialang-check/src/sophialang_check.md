#implementation

> `sophialang-check`: the simple type checker. Whether the calls, cases and results of a hashed definition fit. Source: `sophialang_check.rs` (what callers see), `check.rs` (the rules), `types.rs` (types: computing, comparing and showing them), `code.rs` (definitions as nodes).
>
> Sources: [[SPEC-003 Sophialang Core v0]] §7a; [[Backlog Sophialang]] B-130. The way of working (a declared type is pushed into a term, a call's type is read off what is called) is ordinary bidirectional checking. code: [[load]], [[well_formed]].

It is optional (SR-78): it changes no id, storing and reading ask it nothing, and `sophia build` runs it only where `sophialang.toml` says `[checks] types = "simple"`.

**Three answers.** A definition is *typed* when nothing is reported. *Wrong* is a place where two known types differ. Everything else is *not decided*, with its reason. The checker never guesses "typed", and calls something wrong only when nothing it leaves alone could change that.

**Not decided:**
- a call that needs dispatch (an operator other than `==` and `!=` on a `data` is one, since a method may take it), `map`, and `getindex`, `length`, `size` and `reshape` for other operands than the built-in ones (B-131);
- `Any` where another type is expected (`Any` itself takes everything);
- two types that differ below a call that cannot be computed further (`Up(add(a, b))` against `Up(add(b, a))`), or by arithmetic on numbers (`At(1 + 1)`), or as `f` and `x -> f(x)`;
- a constructor whose result is written with a shorthand for its type;
- a case that says more about its type, of an indexed `data` such as `Vec(A, n)`;
- a `match` with a written motive; a dependent function without an expected type;
- holes, unresolved names, primitives without a type, and more than `STEPS` steps.

## How it works

- **Types are closures:** a term with an environment. A call binds its argument in the environment, so nothing is substituted and no type is copied. `whnf` computes until the outermost form shows: calls, `let`, `@unsafe`, a `match` on a known value, and the bodies of constants and functions (`const Ints::Type = List(Int64)`). A call that gets stuck in a `match` on a variable stays the call, so that messages and comparisons keep its name.
- **`same` has three answers** too. A difference below something that might compute, is `Unsure`. Two calls of one function with equal arguments are equal without computing them, so a function that never ends is no trouble there. A variable that a `match` is on counts as such, since in a case it stands for one constructor. A smaller universe fits a larger one, also as the result of a function type; the parameters of function types must be equal.
- **A case's fields** come from the constructor's type: a parameter that its result names (`A` in `List(A)`) is the matched type's argument, the others are new variables.
- **Vectors** ([[Array Values]]): `[a, b]` is a `Vector(A)` when all elements have the type `A`, which a value shows in full; `T[a, b]` checks each element against `T`; `v[i]` has the vector's element type and takes a `std.index.Index`, not an integer; `length` is an `Int64`. `==` on two vectors compares them element by element.
- **Matrices** ([[Array Values]]): `reshape(v, m, n)` of a `Vector(A)` and two `Int64` is a `Matrix(A)`; `m[i, j]` has its element type and takes two `std.index.Index`; `size(m, d)` with an `Int64`, and `length`, are an `Int64`. Whether the numbers fit is the run's business, as for `v[i]`.
- **Operators** follow the table in [[sophialang_eval]]. `==` on a `data` is typed only when every value inside can be compared, because the interpreter stops at a function.
- **One mistake, one message:** the type of a reported place is unknown, and an unknown type fits everything.
- **A definition is checked against the declared types of the others.** A body is read only where a type is computed through it, and `Verdict::unfolded` names these definitions: a kept verdict (B-111) holds while the interfaces mentioned and these bodies are the same. "Typed" therefore rests on those definitions being typed themselves.

## Bounds

The machine has its own stack, so the depth of a term does not matter. Work is counted against `Checker::steps`; a verdict that ran out is never "typed". A type in a message is cut after 160 characters, and at most `MAX_PROBLEMS` places of each sort are reported. Each problem has its `Place` ([[definition]]): which term of the definition, and the child numbers down. `sophia build` turns a place into a line and column ([[places]]): of the term, else of the nearest place above that is written, else of the name.

## What it does not claim

Termination, positivity of a `data`, use exactly once (usage 1), and that a `Prop` is proved. `Type{n}` has the type `Type{n+1}`, but the level of a `data` is not compared with its constructors' fields, and a struct is always in `Type`: as a logic this is as weak as `Type : Type`.

## Tests

`tests/check.rs`: written programs with the answer expected, one per rule. `tests/sound.rs`: random programs made to fit are typed, run in [[sophialang_eval]], and give a value of the declared type. When a random one is damaged (an expression of another type, one argument more, a missing case) and still called typed, the interpreter does not stop on a mismatch.

**Abstract types** ([[Abstract Types]] §7) are not built here: a difference from one, or from `Below(P)`, is "not decided", never wrong (B-115).

**Structs with type parameters** (B-126): a call with at most the type arguments has the struct's declared type, with more it is the constructor. A bound (`T<:Real`) is not decided, as all of abstract types.
