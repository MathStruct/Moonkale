#implementation

> The source range of each node of an item's terms (B-130b). Source: `places.rs`.
>
> Sources: [[definition]] (`Place`, the form of a place). code: `places.rs`, [[elab]], [[tree]], [[sophia_build]]

- The elaborator adds a node for every term it builds, in step with its value stack, so the tree of nodes mirrors the term. Nothing of it is in the term: no id changes.
- A node the text does not write (the function of `a + b`, the `Any` of an arrow without a domain) has the range of the node around it. A function's Π and λ chains have the item's range down to the written parts.
- `find` walks a `Place` as far as it is written and returns the last range.
- `TreeItem::places` holds them for a source tree. An editor's text does not use them yet.
