---
title: moonkale-math
tags: [crate, math, markdown]
---

# moonkale-math

The one parser for math in Markdown (WP-36). It finds every formula of a document in every delimiter form of [Math Delimiters and Renderers](../../markdown/editors/Math%20Delimiters%20and%20Renderers.md): `$…$`, `$$…$$`, `\(…\)`, `\[…\]`, the doubled-backslash forms, `` $`…`$ ``, ```` ```math ```` and `~~~math` fences, and bare LaTeX display environments: every environment KaTeX declares with `type: "array"` in `packages/ext-api/assets/katex-renderer.js` (`equation`, `align`, `aligned`, `gathered`, `cases`, `dcases`, `CD`, the matrices, …). A starred name (`align*`) is read as its base name.

- Code spans and blocks, HTML, link destinations and reference definitions, front matter and tables' pipes never hold math. Prices such as "$5 and $6" stay text.
- A delimiter that does not close inside its block is text. Inline forms do not span lines; display forms may, inside their block.
- `$$…$$` is display when it starts its line's content (after a list, task or quote marker, or a heading's marker) and nothing but white space follows it on its last line, so a formula on a line of its own in a paragraph is display. Text, code, emphasis or HTML before it on the line makes it inline.
- A formula records its delimiter, whether it is display, and a language marker (`typst` as a word of its own, or the `math typst` fence).
- Offsets refer to the original source; nothing is rewritten. `Formula::text(source)` gives the formula's text without the container prefixes (quote markers, list indentation) that sit inside its span.
- Tables: `| $a$ | $b|c$ |` with a two-column delimiter row is no table, so the line is a paragraph and `b|c` is a formula. With three columns the pipe splits the cell, so only `a` is math. `$b\|c$` keeps the cell; its body holds `\|` as written, and a slice that renders it must unescape it.
- The parse runs inside a guard: a panic in pulldown discards the partial result and `find` returns no formulas, so callers need not catch anything. Control characters NUL, VT and FF are rejected before the parser, as in `code-view`'s `markdown_guard`; `code-view` keeps its own copy until its editors move onto this crate.
- Work is linear in the document: escapes are read once per region, every closer kind is searched once per scan, and each line's end is read once. The tests count loop steps, not time.

## Keeping the source through an editor

`protect(source)` wraps each formula a Markdown editor without these delimiters would rewrite (all but `$…$`, a `$$` block and a plain ```` ```math ```` fence) in code marked with U+2063, and `restore` unwraps it (P-249). Inside a line it is a code span holding the raw source, line ends as `␤`; a display formula on lines of its own, between blank lines, is a `math-raw` block without the container prefixes, which `restore` takes from the closing fence. `Protected::faithful` is false when the source cannot be given back exactly: then the editor must not write over it. Line ends come back as `\n`. The pair needs no table, so an edit inside the code is kept.

## Which renderer

`classify(text, marker, preference)` (and `Formula::classify`) says which renderer to try first, which second, and why. It renders nothing. In this order:

1. the formula's marker: only that renderer, over `force` too;
2. `force`: only that renderer;
3. a `\command`, `_{…}` or `^{…}`: LaTeX;
4. else a Typst signal (a symbol or operator name without a backslash, a modifier such as `arrow.r`, a math call such as `frac(`, `"text"`, `_(…)`, `->`, `=>`, `!=`): Typst;
5. else other braces or `\,` `\{` `\\`: LaTeX;
6. else a tie: the first of `order`.

Under 3 to 6 the other renderer is second. The names are in `src/names.rs`, taken from `codex` 0.3.0 and `typst-library` 0.15.1; look them up again when Typst is upgraded. Two exceptions keep LaTeX prose-math from reading as Typst: `AA^T` is no double-struck A, and `!=` counts only after a space (`n!=…`). The work is one pass over the formula.

It is pure (pulldown-cmark, the vendored patched copy) and builds for wasm. The `native_math_parser` in `code-view` is unchanged; the editors move onto this crate in later slices. The fuzz target `math_delimiters` checks the invariants of every result and of the classifier on any input.
