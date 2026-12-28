#implementation

> Printer: core definitions → text in a profile. Source: `print.rs`.
>
> Sources: [[SPEC-005 Rendering Profiles]] §3 to §7. code: `print.rs`

- **Binder names:** display names where they are usable. Otherwise `x`, and `_` when unused. Names are freshened against the scope, the items being printed and the built-ins.
- **References:** printed by name only after checking that the name resolves back. Otherwise as `#hex` or `##hex`.
- **Members of the printed recursive group** are printed by their names, and so are drafts after a parse.
- **Infix** for the built-in operators, with minimal parentheses.
- **Brackets** for the built-ins `vect` and `getindex`: `[a, b]`, `v[i]`, `m[i, j]`, `T[a]`.
- **`let` and `match`** print as indented blocks in the profile's block style (2026-10-21): `let x = v` … `end` with `blocks = end`; `let x = v {` … `}` and `match s {` … `}` with braces; `let x = v:` and `match s:` with indentation (display only). Before, they always ended in `end`, so a Rust-profile text mixed both styles (found by Moonkale's desktop check). Negative literals are parenthesised, so a block body never starts with `-`.
- **Profile settings honoured:** `kw.function`, `blocks` (`end`, braces, indent), `type.annotation`, `operators`, `index.base` (for `@index` only).

**Everything hashed is printed (2026-12-26, B-097, B-101).** Defects of the Gemini review (G-BUG-02 to 06), and three more of the same kind found on the way:
- **Usage and implicitness** print on every binder, pattern variables and rule variables included (those two were dropped): `@erased x`, `@linear x`, `{x}` (implicit and erased, as before), `{@linear x}`, `{@many x}` (implicit and unrestricted, which used to read back as erased). A function with such parameters keeps its `function f(…)` form.
- **A match's motive** prints as `@motive(M)` after the data type.
- **Names:** a keyword used as a name is written in backquotes (`` sample.`let` ``, `` Bool.`true` ``). A field, constructor or primitive name that is no segment is written as a string; a constructor used to be renamed `c`. Of constructors with the same name, only the first is written by name, the others as `@con(T, j)` and `@ctor(j)`.
- **Unresolved names** are never captured: no binder of the item takes a name that is unresolved somewhere in it (`x_1 -> x`). What a path cannot express is `@unresolved("a", "b")`. A name that resolves by now prints as it is, so saving resolves it ([[SPEC-005 Rendering Profiles]] §5).
- `Uses` keys a binder by the kind of node and its address: a case and the term in it can share an address.

**Positions** (B-042): the constructor of the pinned `std.index.Index` around a literal offset prints as `@index(k)`, `k` counted by the profile's `index.base` ([[SPEC-005 Rendering Profiles]] §4). The display setting applies to code written with `Index` only.

**Not yet:** `type.show`, `implicit.show`, `generic.call`, and comments inside bodies (SP-001).

**Any depth (2026-10-24, SP-015).** `term_level` and `occurs` go through `deep::grow`. Three costs that grew faster than depth, found at 4 000 levels and fixed: (Superseded the same day: every pass now uses explicit stacks and `deep::grow` is gone; see below.)
- whether a binder is used was an `occurs` walk per binder (quadratic); now `binder_uses` computes it for a whole item in one pass;
- `fresh` scanned the scope for each candidate suffix (cubic for a chain of same-named binders); now `Scope` counts names and keeps, per base name, the smallest suffix that might be free (same names as before: 1 000 generated definitions print identically in both profiles);
- indentation grew 4 columns per nested block, so text was quadratic in depth; it now stops growing at 64 levels (`MAX_INDENT`), keeping the line breaks.
Measured (release, `tests/deep.rs` probe): at 16 000 levels a sum chain prints in 56 ms, a lambda chain in 29 ms, a let chain in 5.0 s for 8.5 MB. **Still superlinear:** each level copies its children's text into its own string, which dominates for nested `let`s; the fix is a printer that writes into one buffer or builds a document tree (SP-015 step 1b).

**An explicit-stack printer (2026-10-24, SP-015 step 1b).** Terms are no longer printed recursively. `Printer::doc` runs a machine of steps: `Eval` a child at a minimum level, `Push` / `Pop` / `Truncate` scope names, `Indent`, `Combine` the top children's text with literal pieces, and `Con` for constructors. Each node is planned when its `Eval` step runs, so scope and indentation are exactly what the recursive printer saw, and binder names are chosen the same way. Text is collected as a tree of pieces (`Doc`) and joined once (`flatten`), so no parent copies its children's text. `binder_uses` and `occurs` use explicit stacks too.
- **Same output:** the 1 000 generated definitions and the 18 sample definitions print byte-identically in all four profiles (compared with the previous build); 20 000 random round trips pass.
- **Linear:** at depth 100 000 (release) a sum chain prints in 0.31 s, a lambda chain in 0.06 s, a let chain in 0.20 s for 53 MB; before, a let chain took 5.0 s at 16 000 levels.
- **Any depth on wasm:** no recursion is left in printing (`sophia-interface/tests/wasm_deep.rs`).

**`match` on `Bool`** (B-125): its cases print as `false` and `true`, without backquotes although both are keywords.

**`struct`** (B-123): the layout of a nominal entity prints as `struct Name` with its fields (`ToPrint::nominal`); a layout with a name of its own stays `layout Name`. A `match` on a struct prints its case with the struct's name.

**Abstract types** (B-115): `Below(P)` prints as `<:P` after a binder's name, as ` <: P` after the name of a struct, layout or abstract type, and as `Type <: P` elsewhere, at the level of a comparison.

**Methods of built-ins** (B-123). A method names an operator by itself (`method +(…)`). `print_built_in_checked` prints methods that follow the text of their type, and reads them back ([[read_back]]).

**Type parameters** (B-126): a layout's binders print as a list. A `data` prints with a list when all its constructors begin with the parameters of its declared type, with the same marks, and give the type back at them; otherwise in the long form. Both have the same content id.
