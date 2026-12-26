#design

> **Status: accepted (2026-12-26, Daniel), together with [[SPEC-012 Sophialang Source Files]], which has the details.** Related: SR-163, SR-28, SR-148, SR-149; [[SPEC-010 Store-Truth Folders and Generated Files]], [[SPEC-011 Sharing a Store-Truth Folder]]; ADR-0030 (Moonkale). **An exception to ADR-0030** for sophialang source, and **to SR-28** for the configuration file.

## Context

sophialang needs a home for the code written in it: a standard library, tests and examples. ADR-0030 makes the store the truth for everything that is not a legacy folder. But the project lives on GitHub, and a database file there has no useful diff, review or merge. The text export of a store (SPEC-011) is a draft and not built.

The core is also still changing. Each change of the normaliser gives every definition a new id, and nothing is worth migrating yet.

Daniel, 2026-12-26: "in future the store is the truth. For now […] just develop it in .sph files together with a configuration file (defining the language elements). If we finally move of github then the store [is] the truth." And: "make .sph files hash free with namespaces and all that things and then take the hashes in the store as they land? Similar to unison? And then once we have a stable language we can keep the IDs?"

## Options

1. **The store is the truth now**, shared through SPEC-011's export. Correct in the end, but it needs SPEC-011 built first, and reviews would show records beside text.
2. **Files are the truth, with ids written into them.** Every clone agrees on every id, but the text is noisy, and ids change with every change of the core.
3. **Files are the truth, without ids.** The store computes them. Nominal entities (generic functions, relations), whose ids are random today, need another rule.

## Decision

Option 3, in three stages:

| stage | truth | ids | ends when |
|---|---|---|---|
| **1. Growing** | `.sph` files in git | computed at each build; a nominal id is derived from the entity's full name | Daniel declares the language stable |
| **2. Frozen** | `.sph` files in git | the ids of that day are kept; one committed list maps names to nominal ids | the project leaves GitHub |
| **3. Store** | the Sophia store (ADR-0030 as written) | kept | — |

"The language is stable" and "the project leaves GitHub" are different events, which is why stage 2 exists. If they coincide, it is skipped.

The Rust crates (hash, store, core, parser) stay ordinary source in git in all stages, until sophialang can run its own tools (M6).

## Consequences

- In stage 1 a store is a cache. The core may change without a migration.
- In stage 1 renaming a generic function or a relation changes its id and those of its dependents. From stage 2 on a rename moves a label only.
- Evidence worth keeping (proofs, test history, equivalences) starts at stage 2.
- Names and namespaces stay in all stages, as labels. Files and folders carry no meaning in any stage.
- A tool must not rewrite a `.sph` file before comments survive printing (B-041).
- SPEC-010 and SPEC-011 stay as they are, for stage 3.
