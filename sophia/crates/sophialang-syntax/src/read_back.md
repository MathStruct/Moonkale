#implementation

> The printer checks itself (B-110): a text is parsed, elaborated and hashed again before it is shown. Source: `read_back.rs`.
>
> Sources: [[Adopting from Rattle, Qbiq and julia-in-lean]] 1; [[SPEC-005 Rendering Profiles]] §5, rule 2. code: `read_back.rs`, [[print]], [[elab]], `tests/read_back.rs`

A printer fault used to show a text that stands for another definition, and saving it would store that one. The tests search for such faults on random definitions; this module looks at the text at hand.

- `read_back(env, ns, items, text)` is the check: the same number of items, the same names, relations and structs as what they are, the same content ids.
- `print_checked(env, ns, profile, items)` prints and checks. With a fault, `Checked::mismatch` says why, and `Checked::text` is the core form, **every line a comment**, so it defines nothing.

**Details:**
- **The usual case costs one parse and one normalisation.** Only when an id differs or is missing are the originals hashed too.
- **An unresolved name that resolves by now** may read as what it resolves to (the exception of SPEC-005 §5). Both sides are compared with such names replaced, resolved by the elaborator's own rule (`elab::resolve_path`), so the text's own items and constructors count as well.
- **No limits.** The limits of [[lexer]] bound what a user sends. A long definition is no fault of the printer. Saving it is still refused by the limits.
- **Display-only profiles** (`python`, `core`) are not checked: nobody reads their text back.
- **A recursive group needs its ids.** Without them the printer writes `@member(k)`, which does not read back. The check catches it.
- A panic while reading is a mismatch, as in `parse_text`.

**What it does not compare:** what is not hashed: binder names, constructor and field names. A text with other constructor names but the same ids passes.

**For callers:** a commented core form must not count as "the definition was removed". In a generated file it defines no name, and accepting a file removes the names it no longer defines (SR-155, SPEC-010 §8). `sophia-interface` has to report such a name separately, as it does aliases. **Not wired in yet:** `Interface::export` and `fetch_text` still call `print` (the rest of B-110, after B-105).

**Cost:** measured by [[sophia-bench-print]].

**Generic functions** (B-123): `print_generic_checked` prints `generic NAME` and the methods, sorted by their text, and reads them back the same way, comparing the set of method ids.
