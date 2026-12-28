#implementation

> The comments of a definition, kept as annotations of kind `comments` (B-041). Source: `comment_sets.rs`.
>
> Sources: [[SP-001 Comments inside a definition body]]. code: `comment_sets.rs`, [[batch]], [[source_build]]

- **A set** is one name's comments on one record: places and lines. The places are the language's (sophialang's anchors, [[comments]] in the syntax crate); the store does not read them.
- **Payload:** the name, a number `n`, then places and lines, framed. The highest `n` for a name is current; an empty set says the comments were removed. Older sets stay.
- **Reading** (`comments_in`): the name's newest set; else the newest set of the same content under another name, so a rename keeps them; else the lines of the superseded content, above the definition, so an edit without text loses none.
- **Writing** (`Batch::comments`): nothing is written when the store already reads the set.
- **A namespace's own comments** (B-132, `CommentSet::of_namespace`): one set named by the namespace, places `head` and `tail`, on a subject derived from the path, which is no record. So a rename of a namespace does not carry them, and `comments_in`'s fallbacks never apply to them.
- **Bounds:** 512 places and 64 KiB per set (`CommentsTooLarge`). A payload that is not a set within them is ignored: stores are copied between machines.
- **A store built from source files** has one set per commented name, numbered 1, and `replace_sources` removes every other with `WriteTx::remove_annotation`; only the name's own set applies there. An unchanged tree writes nothing.
- They are ordinary annotations, so `give_truth` and `take_truth` carry them (SPEC-010 §7).
