---
title: moonkale-math
tags: [crate, math, markdown]
---

# moonkale-math

The one parser for math in Markdown (WP-36, slice 1). It finds every formula of a document in every delimiter form of [Math Delimiters and Renderers](../../markdown/editors/Math%20Delimiters%20and%20Renderers.md): `$…$`, `$$…$$`, `\(…\)`, `\[…\]`, the doubled-backslash forms, `` $`…`$ ``, ```` ```math ```` fences, and bare LaTeX display environments.

- Code spans and blocks, HTML, link destinations and front matter never hold math. Prices such as "$5 and $6" stay text.
- A delimiter that does not close inside its block is text. Inline forms do not span lines.
- A formula records its delimiter, whether it is display, and a language marker (`typst` as a word of its own, or the `math typst` fence).
- Offsets refer to the original source. Nothing is rewritten.

It is pure (pulldown-cmark, the vendored patched copy) and builds for wasm. The `native_math_parser` in `code-view` is unchanged; the editors move onto this crate in later slices. The fuzz target `math_delimiters` checks its invariants on every input.
