#design #definition

> **Accepted by Daniel on 2026-12-26, with the three recommendations at the end. Steps a to d of the order below are built (B-120, B-121, 2026-12-26).** Drafted the same day (Claude, Sophia). How sophialang code is kept in `.sph` files, what the configuration file beside them holds, how a store is built from them, and how ids are kept later. It carries out [[S-ADR-0013 sophialang source lives in files until the store takes over]] (SR-163).
>
> Sources: Daniel's messages of 2026-12-26; Unison's scratch files and codebase ([[Adopting from Unison]], 9, 12); [[SPEC-001 Sophia Store v0]] §4.3, §4.5, §5; [[SPEC-005 Rendering Profiles]]; [[SPEC-010 Store-Truth Folders and Generated Files]]. code: `crates/sophialang-syntax` (`parser.rs`, `resolve.rs`, `elab.rs`), `crates/sophialang-core/src/samples.rs` (`builtin`), `crates/sophia-hash/src/merkle.rs` (`nominal_id`).

## 0. Scope

**In scope:** the files, the configuration, building a store from them, ids in stages 1 and 2 of S-ADR-0013, the move to stage 3.

**Out of scope:** stores whose truth is the store (SPEC-010, SPEC-011); code in other languages; rewriting files from a store (waits for B-041); running code (M4).

## 1. Requirements met

SR-163 (files and a configuration), SR-13 (the core can be replaced), SR-29 (Julia's behaviour when in doubt), SR-77 (nothing is overwritten silently).

## 2. The files

```julia
namespace std.list

# Comments stay, because a person or an agent writes this file.
data List({A::Type})
    nil :: List(A)
    cons :: A --> List(A) --> List(A)
end

function singleton({A::Type}, x::A)::List(A)
    …
end
```

1. A file has the ending `.sph`, is UTF-8, and starts with **`namespace <path>`** (comments and empty lines may come before). Its definitions get their names in that namespace.
2. **Where a file is means nothing.** Moving, splitting or joining files, or reordering definitions, changes no id. Several files may share a namespace. The same full name defined twice is an error that lists both places.
3. **No ids in a file.** `#…` references and `@member` are errors here. They remain valid in an editor's text.
4. The syntax is one: the `julia` profile's (SPEC-005 §7), with `@…` markers where the syntax has no better form. A reader's own profile changes what they see in Moonkale, never what is committed.
5. **`#!` is reserved for Sophia's remarks** (2026-12-26, B-041): a line starting so is not a comment of anyone's, and `sophia build`, a save and an accept report one they did not write. Comments above `namespace` (or on its line) and after the last definition are the **namespace's** (2026-12-27, B-132): a build keeps them, one block per file, each distinct block once, in the order of their lines and not of the file names. An export writes the head above its definitions, closed by a `#!` line, and the tail after them; an accept reads them back.
6. **A file counts positions from 1** (2026-12-27, B-042): `@index(1)` is the first element, whatever profile a reader has chosen. The text decides the id, so it cannot depend on who builds it.
7. Names resolve as SPEC-005 §6 and [[resolve]] say: innermost namespace first, then outwards, then the built-ins.

## 3. The configuration

One file, `sophialang.toml`, at the root of the tree. `[identity]` and `[syntax]` are apart because they differ in what a change costs.

```toml
format = 1
stage = "growing"              # "growing" or "frozen"

[identity]                     # a change here can change ids
normaliser = "sophialang-core@1"
types = ["Any", "Int64", "Float64", "Bool", "String"]   # shortened here
functions = ["+", "length", "map"]                       # shortened here
prims = { add_int = "Int64 --> Int64 --> Int64" }        # shortened here

[syntax]                       # a change here changes no id
function = "function"
blocks = "end"
annotation = "::"
operators = { "+" = "sum", "*" = "product", "==" = "comparison" }   # name = precedence group

[checks]                       # optional; a change here changes no id
types = "simple"
```

- **The configuration selects and declares; it does not implement.** A keyword's grammar, a primitive's meaning and the normaliser are Rust code. A build compares `[identity]` with what the program supports and refuses on any difference, naming the entry. So the file states which language a tree is written in, and an old program cannot misread a new tree.
- `prims` gives each primitive its type. Its meaning, and the comparison with Julia, is B-113.
- **As built (B-120):** the lists `types`, `functions` and `operators` must be exactly the program's. A build compares `prims` with the program's table of operations ([[prims]]): a listed name must be in it with that type, or be one it lists as without a meaning. It also checks that each type can be read, and refuses a file that uses a primitive the file does not declare. The `[syntax]` settings must be the `julia` profile's, the only ones supported.
- `[syntax]` takes over the settings of SPEC-005 §3 for committed files. A reader's own settings stay in the database (SR-28).
- **`[checks]`** asks for checks besides the mandatory ones ([[SPEC-003 Sophialang Core v0]] §7). `types = "simple"` runs [[sophialang_check]]: a wrong type refuses the build, and what it does not decide is listed. Without the entry no types are checked. An unknown name is an error, so a misspelt one cannot switch the check off.
- Growing the language: add the Rust code, then the entry. As more of the language is defined in sophialang (M6), entries move from this file into `.sph` files. The file should shrink.

## 4. Building a store

`sophia build <folder> --store <path>`:

1. Read the configuration and check it (§3).
2. Read every `.sph` file below the folder, bounded as in SPEC-005 §6. Links that lead outside the folder are refused.
3. **Resolve and elaborate all files as one text.** Definitions may refer to each other across files, recursively too. (Today only definitions within one text can, so this is new.)
4. Normalise, compute ids, write records, names and memberships in one transaction. An error in any file writes nothing.

**Rules:**
- **The result depends only on the configuration and the definitions**, not on file names, order or machine.
- **A name that does not resolve is an error.** Holes are allowed, and listed. (An editor's save stays lenient, SPEC-005 §6.)
- The store is a cache: deleting it loses nothing.
- A rebuild reports names added, removed and changed, and separately the definitions whose id changed **only because a reference now resolves to something else**. A new definition in an inner namespace can capture a name an older one meant, and nobody would see that in the diff of the files.

**As built (B-120, [[sophia_build]], [[source_build]]):**
- A build refuses a store that has names of its own, and marks the one it makes as derived, so nobody edits it past the files. With the CLI's default the store is `.sophia/store.sqlite`, which git ignores.
- A captured name is reported when the path as it stands in the file means something else than among the last build's names, and the definition did refer to the old meaning.
- Text and hidden entries: a link inside the folder is skipped, as its target is read where it is; names that start with a dot are skipped.

## 5. Ids

**Content ids** need no rule: they are computed (SPEC-001 §4).

**Nominal ids** are random today (`fresh_nonce`), so two clones would differ. In a build from files the nonce is

```
nonce = BLAKE3(field("sophialang", "named-nominal-v1") ‖ field("path", full name))
nominal_id = SPEC-001 §4.3, with this nonce
```

as the built-ins already do with their names. Language and kind are in the id already. A store that is its own truth keeps random nonces.

**What this costs in stage 1:**
- A rename gives a new id, and new ids to everything that refers to it.
- A name that is deleted and later used for something else gets the old id again. So **nothing recorded about a nominal id may outlive a rebuild** unless it also names the content it was recorded for (the member set's digest). Facts about content ids may.

## 6. Freezing (stage 2)

`sophia freeze <folder>` sets `stage = "frozen"` and writes `sophialang.ids`, sorted lines of `<full name> <kind> <nominal id>`. This is the only file that holds ids. From then on:

- a nominal entity takes its id from the list, and **a rename edits the name on its line and keeps the id**;
- one without a line is an error; `sophia build --assign` adds a line with a random id. A line without an entity is an error too, so that a half-made rename is seen;
- the normaliser may change only with the migration of SPEC-001 §4.5. Content ids are not in the list, because they follow from the files and the normaliser;
- git merges the list by line; two branches that add different names do not conflict in meaning.

**Before freezing:** the normaliser has no open bug that changes ids; effects, arrays and mutation are in the core; the P0 gate (SR-89) passes end to end; Daniel declares it.

## 7. Moving into the store (stage 3)

One last `sophia build` into a store that is then switched to store truth. Ids do not change, which a check compares for every name. The `.sph` files become generated files (SPEC-010 §4). Comments have to be in the store by then (B-041).

## Acceptance

1. Two clones built on two machines, on each backend, give the same ids for every name, nominal ones included.
2. Moving, splitting and joining files and reordering definitions changes no id (a property test on generated trees).
3. Recursion across files gives the ids that the same definitions in one file give.
4. A definition defined twice, an unresolved name, an id in a file and an unsupported configuration entry are each refused with file and line, and the store is unchanged.
5. A captured name is reported (§4).
6. After freezing, a rename changes no id; without its line the build refuses.
7. The sample program, written as `.sph` files, builds.

## Order of building

| step | what | needs |
|---|---|---|
| a | the `namespace` line; elaborating several texts together | — |
| b | the configuration and its check | — |
| c | `sophia build` with name-derived nominal ids, the report | a, b |
| d | the sample and a first `std` as `.sph` files, built in CI | c |
| e | `sophia freeze` | c; not before the language is near stable |
| f | writing files back from a store | B-041, B-110 |

**As built (B-121):** `sophia/lang/` holds `sophialang.toml`, `sample.sph` and `std/` (`bool`, `nat`, `option`, `list`). `norm` of the sample is left out, because it calls `math.sqrt`, which does not exist. CI shows that the files build, that every text reads back, and, since B-127, that every `test` passes. Since B-130 a build of it also checks types. Writing them showed two gaps in the language: branching on a `Bool` (B-125) and parameters of a `data` (B-126), both closed since.

A `struct` has a text since 2026-12-27 (B-123, step a) and is nominal as a relation is, by its full name. Text has no form yet for a generic function's methods; they need syntax before `std` can use dispatch (B-039). See [[Generic Functions and Structs]].

**Abstract types** have a text since 2026-12-28 (B-115): `abstract Shape`, `abstract Round <: Shape`, `struct Circle <: Round`, `data Vec(A::Type) <: Seq(A)`, `struct Dual(T<:Real) <: Real`, and the bound `T<:Real` of a type parameter. They are nominal, by their full name. `Number`, `Real`, `Integer` and `AbstractFloat` are built in. See [[Abstract Types]].

## Decided with the acceptance (Daniel, 2026-12-26)

1. **The namespace comes from the first line of the file, not from the folder,** since folders are to disappear.
2. **The source lives in `sophia/lang/`** in this repository.
3. **The configuration declares what the Rust code implements.** Defining new syntax freely would be an extensible grammar, as in Qbiq or Lean. That is a much larger step and belongs with macros (B-040).

## Related

[[S-ADR-0013 sophialang source lives in files until the store takes over]] · [[SPEC-005 Rendering Profiles]] · [[SPEC-010 Store-Truth Folders and Generated Files]] · [[SPEC-011 Sharing a Store-Truth Folder]] · [[Adopting from Unison]]
