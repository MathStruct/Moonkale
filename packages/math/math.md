---
title: moonkale-math
tags: [crate, math, markdown]
---

# moonkale-math

The one parser for math in Markdown (WP-36). It finds every formula of a document in every delimiter form of [Math Delimiters and Renderers](../../markdown/editors/Math%20Delimiters%20and%20Renderers.md): `$…$`, `$$…$$`, `\(…\)`, `\[…\]`, the doubled-backslash forms, `` $`…`$ ``, ```` ```math ```` and `~~~math` fences, and bare LaTeX display environments (the KaTeX list: `equation`, `align`, `aligned`, `gathered`, `Bmatrix`, …; `dcases` and `CD` are text).

- Code spans and blocks, HTML, link destinations and reference definitions, front matter and tables' pipes never hold math. Prices such as "$5 and $6" stay text.
- A delimiter that does not close inside its block is text. Inline forms do not span lines; display forms may, inside their block.
- `$$…$$` is display when it stands alone on its line, and inline when other text stands on the same line.
- A formula records its delimiter, whether it is display, and a language marker (`typst` as a word of its own, or the `math typst` fence).
- Offsets refer to the original source; nothing is rewritten. `Formula::text(source)` gives the formula's text without the container prefixes (quote markers, list indentation) that sit inside its span.
- A table cell is one piece of text: pulldown keeps `$b|c$` in one cell, so `b|c` is a formula.
- The parse runs inside a guard: a panic in pulldown discards the partial result and `find` returns no formulas, so callers need not catch anything. Control characters NUL, VT and FF are rejected before the parser, as in `code-view`'s `markdown_guard`; `code-view` keeps its own copy until its editors move onto this crate.
- Work is linear in the document: escapes are read once per region, and every closer kind is searched once per scan. The tests count loop steps, not time.

It is pure (pulldown-cmark, the vendored patched copy) and builds for wasm. The `native_math_parser` in `code-view` is unchanged; the editors move onto this crate in later slices. The fuzz target `math_delimiters` checks the invariants of every result on any input.
