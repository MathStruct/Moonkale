#implementation

> `sophialang-eval`: runs closed sophialang terms and `test` definitions. Source: `sophialang_eval.rs` (what callers see), `code.rs` (definitions as nodes), `machine.rs` (the machine), `ops.rs` (the operators).
>
> Sources: [[SPEC-003 Sophialang Core v0]] §7 (call by value over the erased term); [[Backlog Sophialang]] B-127, the first slice of M4's interpreter. code: `sophialang-core`.

**What runs:** functions, `data` and its constructors, `match` (on a `data` or a `Bool`), `let`, recursion alone and in groups, constants, and the operators below. **What does not yet,** and says so: `getindex`, `length`, `map`, every `@prim`, calls of a nominal generic function (dispatch), relations and rules. There are no effects in the core, so this slice decides nothing of B-114.

- **Strict, left to right.** `f(a, b)` runs `f`, then `a`, applies, then `b`, applies. In a language without effects the difference to "all arguments first" shows only when something does not end.
- **Erased means not run.** An argument with usage 0 is never computed. The declared type decides which these are: for a constructor its type, for a function its signature. (The text form stores a parameter's usage in the signature only, not on the function term. The well-formedness checks ([[well_formed]]) compare them.) Using an erased value is an error.
- **`@unsafe(aspect, t)`** runs `t` as written.
- **Each constant is computed once per run.** One that needs its own value is an error.
- **No types are checked.** A `match` compares the value's data type with the one written, and operators refuse operands of different types, so a wrong program stops with a reason.

## Bounds

`Limits`: steps, depth (results waited for; a tail call adds none), and values made. The machine has its own stack, definitions are compiled with a work list, and values live in tables dropped as a whole, so neither deep recursion nor a deep value nor a deep term can overflow the thread's stack. Nothing is freed during a run: this is an interpreter for tests, not the runtime.

Every run starts from nothing, so the number of steps does not depend on what ran before. Kept results ([[test_results]]) need that, and `VERSION` stands for the interpreter in their key.

## The operators

Both operands must have the same type, one of those listed. The meaning is Julia's. The comparison with real Julia is B-113 and has not been done.

| | `Int64`, `UInt64` | `Float64` | others |
|---|---|---|---|
| `+` `-` `*` | wrap around | IEEE 754, to nearest | — |
| `/` | both converted to `Float64`, then divided | IEEE 754 | — |
| `==` `!=` | by value | IEEE 754: NaN differs from itself, `0.0 == -0.0` | `Bool`, `Char`, `String`; a `data` by structure, without erased fields |
| `<` `<=` `>` `>=` | by value | false with a NaN | `Bool` (`false < true`), `Char` and `String` by code point |

Functions and types cannot be compared.

Tests: `tests/eval.rs`. Among them random programs of arithmetic, bindings and branches against the value Rust gives, and recursion 100 000 deep on a 256 KiB stack.
