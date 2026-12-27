#implementation

> `sophialang-check`: the simple type checker. Whether the calls, cases and results of a hashed definition fit. Source: `sophialang_check.rs` (what callers see), `check.rs` (the rules), `types.rs` (types: computing, comparing and showing them), `code.rs` (definitions as nodes).
>
> Sources: [[SPEC-003 Sophialang Core v0]] §7a; [[Backlog Sophialang]] B-130. The way of working (a declared type is pushed into a term, a call's type is read off what is called) is ordinary bidirectional checking. code: [[load]], [[well_formed]].

It is optional (SR-78): it changes no id, storing and reading ask it nothing, and `sophia build` runs it only where `sophialang.toml` says `[checks] types = "simple"`.

**Three answers.** A definition is *typed* when nothing is reported. *Wrong* is a place where two known types differ. Everything else is *not decided*, with its reason. The checker never guesses "typed", and calls something wrong only when nothing it leaves alone could change that.

**Not decided:**
- a call that needs dispatch, and `getindex`, `length`, `map` (B-131);
- `Any` where another type is expected (`Any` itself takes everything);
- a comparison of types that needs a function's or a constant's value (B-130c), or `f` against `x -> f(x)`;
- a case that says more about its type, of an indexed `data` such as `Vec(A, n)`;
- a `match` with a written motive; a dependent function without an expected type;
- holes, unresolved names, primitives without a type, and more than `STEPS` steps.

## How it works

- **Types are closures:** a term with an environment. A call binds its argument in the environment, so nothing is substituted and no type is copied. `whnf` computes until the outermost form shows: calls of written functions, `let`, `@unsafe`.
- **`same` has three answers** too. A difference below something that might compute, such as `Up(pred(one))` against `Up(Nat.zero)`, is `Unsure`. A variable that a `match` is on counts as such, since in a case it stands for one constructor. A smaller universe fits a larger one, also as the result of a function type; the parameters of function types must be equal.
- **A case's fields** come from the constructor's type: a parameter that its result names (`A` in `List(A)`) is the matched type's argument, the others are new variables.
- **Operators** follow the table in [[sophialang_eval]]. `==` on a `data` is typed only when every value inside can be compared, because the interpreter stops at a function.
- **One mistake, one message:** the type of a reported place is unknown, and an unknown type fits everything.
- **A definition is checked against the declared types of the others,** never their bodies.

## Bounds

The machine has its own stack, so the depth of a term does not matter. Work is counted against `Checker::steps`; a verdict that ran out is never "typed". A type in a message is cut after 160 characters, and at most `MAX_PROBLEMS` places of each sort are reported. Each problem has its `Place` ([[definition]]): which term of the definition, and the child numbers down. `sophia build` turns a place into a line and column ([[places]]): of the term, else of the nearest place above that is written, else of the name.

## What it does not claim

Termination, positivity of a `data`, use exactly once (usage 1), and that a `Prop` is proved. `Type{n}` has the type `Type{n+1}`, but the level of a `data` is not compared with its constructors' fields, and a struct is always in `Type`: as a logic this is as weak as `Type : Type`.

## Tests

`tests/check.rs`: written programs with the answer expected, one per rule. `tests/sound.rs`: random programs made to fit are typed, run in [[sophialang_eval]], and give a value of the declared type. When a random one is damaged (an expression of another type, one argument more, a missing case) and still called typed, the interpreter does not stop on a mismatch.
