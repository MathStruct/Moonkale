#implementation

> Comments keep their place through printing (B-041). `extract` anchors the comments of a text, `insert` puts them into a printed text. Source: `comments.rs`.
>
> Sources: [[SP-001 Comments inside a definition body]] (design). code: `comments.rs`, [[lexer]] (`lex_with_comments`), [[parser]], [[elab]]

- **An anchor** is a part of a definition (the definition, its body, a constructor, a field, a premise) and the child indices to a node of its term, in the order of `Term::children`. It names no line and no spelling, so it holds in both profiles. Anchors are computed from the surface tree alone, which the elaborator maps one node to one node; `anchors_name_nodes_of_the_elaborated_term` checks that.
- **Which places:** above a definition, a `let`, what follows a chain of `let`s, a `match` case, a constructor, a field, a premise.
- **Which anchor a comment gets:** on its own line, what starts on the next line of code; after code, what starts on that line; else the innermost place around it. So a trailing comment, or one inside an expression, moves above a place, and stays there from then on.
- **Placing** reads the printed text and finds the same anchors in it: the printer is not involved. A place printed on the same line as another (a rule's premises) takes its comment above that line, and the next read anchors it there.
- **The text of a comment is data.** `insert` splits it at every line break and keeps it from being read as an id (`#` before 64 hex digits).
- **`#!` lines are Sophia's** and are never taken.
- Paths are at most 256 long, so deep terms stay linear; a deeper comment moves up.
- Lines that are no definition's are the namespace's: `trailing`, after the last definition, and `head`, above `namespace` in a file or above the line `HEAD_END` (a `#!` line) in an editor's text.

Used by the interface ([[edit]], [[propose]]) and `sophia build` ([[sophia_build]]); the store keeps the sets. `extract_file` is for `.sph` files.
