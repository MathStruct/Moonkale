#implementation

> Recursive-descent parser: tokens → surface items. Source: `parser.rs`.
>
> Sources: [[SPEC-005 Rendering Profiles]] §6. code: `parser.rs`

The parser is **profile-agnostic**. It accepts:
- `function`, `fn` or `def`;
- `end` blocks or braces;
- `::` or `:` annotations;
- `)::R` or `) -> R` return types;
- `→` or `-->`, and `≤` or `<=`.

So any editable profile's output parses with one parser.

Newlines matter only between the parts of `let`, `match` and blocks, and are ignored inside brackets.

Precedence, loosest first: arrows (lambda `->`, Π `-->`, both right-associative), comparisons (non-associative), `+` and `-`, `*` and `/`, application.

A binder before `->` or `-->` is recovered from the parsed left side (`to_binder`). For `-->`, any other expression is an anonymous domain.

**Binders in lists** (parameters, pattern variables, rule variables) are read by one function: an optional marker (`@erased`, `@linear`, `@many`), braces for implicit, and the marker inside or outside the braces. Without a marker, an implicit binder is erased and any other is unrestricted (2026-12-26, B-097).

**Ranges are checked** (2026-12-26, issue #31): an integer beyond 64 bits, or a universe level or index beyond 32, is an error. It used to be cut off silently.

**Not parsed:** the `python` profile's indentation blocks. That profile is display-only until it has its own parser.

**`let` with braces** (2026-10-21): `let x = v {` body `}` is read when the brace is on the `let`'s line (no newline token between the value and the brace), as `match s {` … `}` already was; otherwise `let x = v [in]` body `end`. The random round trip (`tests/round_trip.rs`, 20 000 cases in both profiles) also checks that Rust text contains no `end` line.

**Diagnostics name tokens as written** (2026-10-21): ``expected `end` (found `)`)``, not the token's Debug form (`Sym(")")`). `Tok`'s `Display` is in [[lexer]].

**Any depth (2026-10-24, SP-015).** `expr` and `atom` (every recursive cycle passes through one of them) call `deep::grow`; the limit is a node budget (`Limits::max_nodes`, counted in `atom`), not nesting. `tests/deep.rs` parses 100 000-deep texts on a 256 KiB stack. (Superseded the same day: every pass now uses explicit stacks and `deep::grow` is gone; see below.)

**An explicit-stack parser (2026-10-24, later).** Expressions are parsed by a machine: `run` keeps a stack of `Frame`s, one for each place where a grammar rule waits for the value of a rule it called (`Arrow`, `Cmp`, `AddLoop`, `PostfixLoop`, `Args`, `Paren`, `LetValue`, `MatchCase`, …). `start` begins a rule, `resume` continues one with a value. The grammar, the spans and the errors are those of the recursive parser; `to_binder` is a loop. Any depth on every target: `tests/deep.rs` (native, 256 KiB stack) and `sophia-interface/tests/wasm_deep.rs` (Node and Firefox) parse 100 000-deep texts. At that depth (release): a 400 KB sum chain parses in 74 ms, a 1.1 MB lambda chain in 75 ms, a 54 MB let chain in 177 ms.

**`<:`** (B-115) is one token. It is read in three places: after the name of an `abstract`, a `struct` or a `layout` (its parent); after a binder's name, `{T<:Real}`, instead of `::`; and after `Type`, `Type <: Seq(A)`. All three give `SKind::Below`, so that a definition called `Below` in the text changes nothing. Anywhere else it is an error.

**Type parameters** (B-126), `struct Dual(T<:Real)` and `data List({A::Type})`: for a struct they become the binders of the layout's declared type. For a `data` the list is copied: into the declared type, without its marks, and in front of each constructor's type, as written. The node budget counts every copy, so a long list with many constructors is refused and not expanded. A parameter without a type is an error.
