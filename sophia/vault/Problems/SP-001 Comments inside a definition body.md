#open-problem

> **Status: built 2026-12-26 (B-041); those of a file are the namespace's (B-132, 2026-12-27).** Related: [[SPEC-001 Sophia Store v0]] §4.2, §6, §9.

**Problem.** Docs are annotations on a definition or a term path, so they are not hashed. But a comment written *between two lines* of a body has no term of its own to attach to. If the parser drops it, the next print loses it. That breaks the expectation, from Moonkale ADR-0028 fact 2, that "comments are part of what people wrote".

**Options.**
1. Attach each comment to the nearest following term path as a `comment` annotation, and have the printer put it back before that term.
2. Allow a `Comment(text, Term)` wrapper in the core that is skipped when hashing. This mixes non-hashed data into the hashed tree.
3. Forbid inline comments in v0, and allow only docs on definitions.

**Leaning.** Option 1. It keeps the hash clean, and the source map (SPEC-005 §6) already relates text spans to term paths. An edit that removes the term marks the comment as orphaned. It is never silently dropped.

## Design (proposal for B-041, 2026-12-26; not built)

**Where.** One annotation of kind `comments` per definition version and name: subject = the content id; payload = the name, a counter `n`, and a list of (anchor, lines). The highest `n` for the name is the current set; an empty list says the comments were removed. Older sets stay as history. It is written in the transaction of the edit (`Store::apply_batch` gains annotations). No content id, table or layout changes; `give_truth` and `take_truth` already carry annotations (SPEC-010 §7).

**Anchor.** The path of a core term node, in no profile's spelling. Anchors are own lines above a definition, statement, match arm, constructor, field or premise. A comment elsewhere (trailing, or inside an expression) moves above the nearest enclosing anchor. Every text save computes all anchors anew from that text, so edits never leave stale paths. This needs a map from text spans to core paths in elaboration, which does not exist yet: the main cost.

**Reading.** The set for (name, content). Without one: the newest set of that content under another name (so a rename keeps them). Without one again: the set of the previous version in the lineage, all above the definition, so an edit made without text loses nothing silently.

**Follows from it.** The export token covers the current sets, so a comment-only change is a change (and a conflict for a stale save). `write_text`, `accept_text` and `sophia build` write sets; the printers of both profiles place them. The graph should not show `comments` annotations as nodes.

**Rejected.**
- *Display data of the record.* Written once, so a comment-only edit is lost; identical definitions would share comments.
- *A `Comment` term skipped by hashing* (option 2). Unhashed data inside the hashed tree, and the same write-once record.
- *No inline comments* (option 3). Comments are part of what people wrote (ADR-0028).
- *A new table keyed by name.* A storage layout change for what annotations already do.
- *Anchoring to lines or tokens of the printed text.* Depends on the profile and the printer's version.
- *Keyed by lineage alone.* Identical content shares a lineage, and old versions would be overwritten.

**Not covered:** comments that belong to a file rather than a definition (above `namespace`, after the last definition). SPEC-012 §5 needs a place for them.

**2026-12-26.** Approved. Built so far: the anchors, `extract` and `insert` ([[comments]]). Storing them in the store is the second part.

**2026-12-26, the second part:** the annotations ([[comment_sets]]), the save and accept ([[text_comments]]), `sophia build`, and `#!` on the lines Sophia writes itself. Where the design said a store built from sources follows the same reading order: it applies the name's own set only. `#!` is reserved (SPEC-005 §5); a person's `#!` line is reported. File comments were B-132.

**2026-12-27, B-132: the comments of a file are the namespace's.** A file is not kept in the store and its place means nothing (SPEC-012 §2), so the owner is the namespace. They are an ordinary comment set ([[comment_sets]]) named by the namespace, with places `head` and `tail`; its subject is a digest derived from the path. No table, meta key or log operation is new, and no content id changes. An editor's text has no `namespace` line, so the head is closed there by one `#!` line; without it a top comment would be read as the first definition's.
