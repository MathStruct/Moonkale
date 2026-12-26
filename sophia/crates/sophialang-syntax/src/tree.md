#implementation

> `.sph` source files: the `namespace` line, and all files of a tree elaborated together. Source: `tree.rs`.
>
> Sources: [[SPEC-012 Sophialang Source Files]] §2 and §4. code: `tree.rs`, [[parser]] (`parse_file`), [[elab]] (`elaborate_in_tree`)

- `parse_file` reads `namespace PATH` and the definitions after it. `namespace` is no keyword, so a definition may still be called that. `#…`, `##…` and `@member` are errors in a file.
- `elaborate_files` puts the definitions of all files into one list, so they may refer to each other in any order, recursively too. `Term::Draft(i)` is the i-th of all.
- **Nothing outside the files is consulted** but the built-ins, so the result depends on the files alone.
- Resolution is that of a text ([[resolve]]): innermost namespace first, then outwards, then the built-ins. One difference: a path such as `list.map` finds an item of the tree too; in a single text only a bare name finds the text's own items.
- `TreeItem::uses` keeps the paths as written. [[sophia_build]] compares what they mean now with what they meant in the last build.
