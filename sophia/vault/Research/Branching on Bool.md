#research #decision

> How sophialang branches on `true` and `false` (B-125). **Decided 2026-12-26: way A** (the orchestrator, since no id changes; Daniel can still overrule), and built the same day. Before, `Bool` had no constructors, so `match b :: Bool` refused `true`, and not even `not` could be written.
>
> Sources: `sophialang-core` (`term.rs`, `encode.rs`) and `sophialang-syntax` (`elab.rs`, `print.rs`) as of 2026-12-26; [[SPEC-003 Sophialang Core v0]] §1 to §3; Julia's `Bool` (`primitive type Bool <: Integer 8 end`).

## The ways

**A. `Bool` stays built in and has two constructors, `false` = 0 and `true` = 1.** A case of a `match` is stored as a constructor number, and the matched type may be a `Nominal`. So `match b :: Bool` with the cases 0 and 1 is a term the core can already store and hash. Only the elaborator and the printer need to know the two names.

**B. `Bool` becomes a `data` of `std`** with the constructors `false` and `true`.

**C. Literal cases in `match`** (`true => …`, `3 => …`, `"a" => …`). A new kind of case in the core.

| | A. built in, two constructors | B. a `data` | C. literal cases |
|---|---|---|---|
| existing ids | all stay | every definition that mentions `Bool`, `true` or `false` changes | all stay; needs a new tag in the encoding |
| what it is equal to | only itself | **every type with two constant constructors** | only itself |
| `==`, `<` and the rest | return `Bool`, as now | must return a type of `std`, so the built-ins depend on a definition | as now |
| primitives and lowering | one bit or byte, as now | the compiler must recognise the definition by its id | as now |
| all cases covered? | two constructors, checked like a `data` | the same | needs a rule of its own; `Int64` always needs a default case |
| proof by cases | the checker gets one entry: `Bool` has these two constructors | from the general rule | as for A, with another form of term |
| what it costs | elaborator, printer, tests | the core, all built-ins, the configuration, the sample | the core, encoder, decoder, both profiles |

## What decides it

**`data` types are structural, and constructor names are not hashed** (SPEC-003 §1, §3). Checked with `sophia build`: `data Bit` with `low` and `high`, `data Colour` with `red` and `green`, and `data MyBool` get one and the same id (`5b73cef6…`). As a `data`, `Bool` would be the same type as each of them. A `Colour` could be passed where a `Bool` is expected, a method for one would be a method for the other, and the printer could show `red` for `true`. A `struct` would be nominal, but it has one constructor.

**Julia:** `Bool` is a primitive type with its own identity. `if` takes only a `Bool`, and anything else is an error. A keeps both. (In Julia `Bool` is also a subtype of `Integer`, and `true + true == 2`. Neither way decides whether sophialang takes that over.)

## Decision: A

- No id changes, and the normaliser stays at version 1.
- One value keeps one form: `true` is the literal `Lit(Bool)`. `Con(Bool, 1)` would be a second spelling with another id, so the elaborator never makes it. A later well-formedness check (SPEC-003 §7) should refuse it.
- A `match` on `Bool` meets the literal: `false` takes case 0, `true` case 1.
- `if c … else … end` can come later as a way to write this `match`, with the same id.

C is useful on its own for numbers and strings. It can be added later and does not conflict with A.

## Related

[[Backlog Sophialang]] B-125 · [[SPEC-003 Sophialang Core v0]] · [[SPEC-012 Sophialang Source Files]] · [[Type Taxonomy]]
