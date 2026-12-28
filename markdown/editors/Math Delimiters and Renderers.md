---
title: "Math — any delimiter, LaTeX or Typst, error only when both fail"
description: A request from 2026-10-14 (unnumbered). Every common math delimiter works ($, $$, \( \), \[ \], and their doubled-backslash forms); each formula renders as LaTeX (KaTeX) or Typst math, whichever it is; it errors only when neither parses. A command normalises a file or folder to one convention.
tags: [spec, markdown, math, typst, katex, planned]
---
**From Daniel (2026-10-14):** Markdown formulas sometimes come in `$`, sometimes `$$`, sometimes `\\(` or `\(` or `\[` or `\\[`, and all this is a pain. The Markdown editor should be robust against these choices, or be able to rewrite a file to one standard. Like the Wypst plugin, it should render in LaTeX formula style or Typst formula style, and only when both fail should it not render and show an error.

Status: **partly built** (WP-36). Built: the shared parser for every delimiter and the classifier of §2 (`packages/math`); in the rich editor, both renderers with the error state, `.moonkale/math.typ`, and every delimiter form kept on save (P-249); the settings `order` and `force`; the *Normalise math* command for one document (§3); formulas indexed as math in search (§4). Not built: the rest of §3 (selection, folder, diff first, marking the language, `normalise_on_save`), formulas in diagnostics (§6), and the shared parser in the native live preview, which still reads `$` and `$$` only. It builds on [[013]] (KaTeX in the rich editor, done) and the Typst-math row of [[Markdown Diagrams and Math]], which had one setting per folder (`"math": "katex" | "typst"`). This request replaces that setting with a per-formula decision.

## 1. Delimiters: read them all

| Form | Display | Where it comes from |
|---|---|---|
| `$…$` | inline | Pandoc, Obsidian, the site (remark-math) |
| `$$…$$` | block (also inline when on one line inside text) | the same |
| `\(…\)` | inline | LaTeX, MathJax |
| `\[…\]` | block | LaTeX, MathJax |
| `\\(…\\)`, `\\[…\\]` | inline / block | Markdown that escaped its backslashes (LLM output, Jupyter exports, some converters) |
| ```` ```math ```` fence | block | GitHub |
| `` $`…`$ `` | inline | GitLab |
| a bare `\begin{equation}…\end{equation}` (also `align`, `gather`, …) | block | LaTeX pasted into notes |

**Rules, so prose and code stay prose and code:**
- Never inside code spans, code fences, HTML blocks, link destinations or front matter.
- **Dollar heuristics (Pandoc's):** an opening `$` must be followed by a non-space, a closing `$` must be preceded by a non-space and **not followed by a digit**. So "costs $5 and $10" is not math. `\$` is a literal dollar.
- A delimiter that opens and never closes within its block is text, not an error. Matching never spans paragraphs, except for `$$` and `\[`, which may span lines inside one block.
- The parser records **which delimiter it saw**, so the file is written back exactly as it was (no silent rewriting on save) and the normaliser (§3) knows what to change.

## 2. Renderer: LaTeX or Typst, per formula

Each formula is tried with **both** renderers: KaTeX for LaTeX, and the `typst` crate already compiled in for the Typst preview, which turns a formula into an SVG cached by content hash. The first that **parses and looks like its own language** renders it. The order is a setting (default: LaTeX first).

**Why "parses" is not enough.** Typst math is often valid LaTeX: KaTeX renders `integral_0^1 x^2 dif x` as italic letters without complaint. So each candidate gets a **confidence**, not only success or failure:
- **LaTeX signals:** `\commands`, `{…}` groups, `^{…}` and `_{…}`, environments.
- **Typst signals:** multi-letter Typst symbols without a backslash (`integral`, `sum`, `alpha`, `dif`, `arrow.r`, `RR`), quoted text `"…"`, `_(…)` and `^(…)` groupings, `frac(a, b)`-style calls, `.`-modifiers.
- A candidate that parses with no signal of its own language and with signals of the other loses to the other.
- **A tie** (`x^2 + y^2`: both parse, neither has signals) renders with the first renderer in the order. Both would look the same anyway.

**Only when both fail** does the formula not render. It then shows its source, outlined as an error, with both messages on hover (KaTeX's and Typst's), and it appears in the diagnostics of that document. It never breaks the rest of the document.

**Settings,** layered like every Moonkale setting (user → folder `.moonkale/markdown.json` → document front matter):

```json
{ "math": {
    "order": ["latex", "typst"],
    "force": null,
    "katex_macros": ".moonkale/katex.toml",
    "typst_preamble": ".moonkale/math.typ"
} }
```

- `order` sets the tie-break and the try order.
- `force: "latex"` or `force: "typst"` switches detection off for a folder or document, which is the old per-folder setting. A formula's own marker (`$$typst …$$`) still wins.

**As built** (2026-12-28). The layers, later ones winning per field:

1. the settings files (user, then the folder's `.moonkale/settings.json`): the same `"math"` object, set by the two choices in the Markdown extension's settings;
2. the folder's `.moonkale/markdown.json` (at most 16 KiB; unreadable means ignored, and the status bar says so);
3. the document's front matter: `math:` with `order:` and `force:`, as block or one-line YAML.

A written `"force": null` (any word but `latex` and `typst`) means detection again, over an earlier layer's `force`; a `force` that is not written inherits. An open Rich view draws its formulas again when a layer changes: the front matter at once, the folder file when it is saved or seen to change. `katex_macros` and `typst_preamble` are not read: the macros are still `.moonkale/katex.json` and the preamble `.moonkale/math.typ`.
- Macros (spec [[013]]) apply to LaTeX; a Typst preamble (`#let` definitions) applies to Typst.
- A formula can also say what it is: `$$typst …$$`, or a fence ```` ```math typst ````, overrides detection.

## 3. Normalise: rewrite a file to one convention

A command, **Normalise math**, for one file, a selection, or a folder:
- **Target delimiters:** `$`/`$$` (the default, which Quartz and Obsidian read) or `\(`/`\[`.
- It also turns doubled backslashes (`\\(`) into single ones and bare `\begin{equation}` blocks into `$$` blocks.
- Optionally, it **marks each formula's language**: `$$typst …$$` for formulas detected as Typst, so another tool or another person's setting reads them the same.
- It always shows a diff first, touches only math (never code or prose), and is one undo step. A folder run lists the changed files and can be reverted as one entry in History.
- **On save:** a folder setting `"normalise_on_save": true` applies it automatically. It is off by default, since rewriting a file someone else also edits should be a choice.

**As built** (2026-12-28): two commands in the palette, *Normalise math delimiters to `$` and `$$`* and *… to `\( \)` and `\[ \]`*, for the active Markdown document, front matter and code left alone. One undo step, and a second run changes nothing. Only delimiters change, plus the line breaks a `$$` needs: a rewritten display formula stands on lines of its own, its `$$` each on a line, with the list or quote prefix (on one line `$$x$$` is inline to Milkdown and to the site's remark-math). A `$$x$$` already in the file is left as it is. A bare environment keeps its `\begin` inside `$$`; ```` ```math typst ```` becomes `$$typst`.

Each rewrite is checked by reading the result again (the same formulas, inline or display, in the same Markdown blocks, still round-tripping through the Rich view) and left out otherwise, so it never changes what a formula means. So these stay as written, and the status bar counts them:

- a ```` ```math latex ```` fence: `$$` has no word for "LaTeX";
- `` $`a\|b`$ `` in a table: in code `\|` means `|`, in a formula ‖;
- a display formula inside other text of a heading or table cell (no lines to give it);
- anything that would read differently: `\(x\)2`, `\(x\)` after a price on the same line, a formula with a blank or list-like line in a fence, or a change that would leave two code spans touching.

The command runs on the UI thread, so its work is bounded and nothing changes when a bound is passed:

- a document over 512 KiB (what a reviewed edit holds) is refused before it is read;
- so is one with more than 4096 formulas to rewrite (the most changes of a reviewed edit);
- a rewrite that reads differently is found by reading the whole result again, halving until the bad ones are alone. All those readings together are capped at 12 MiB, about half a second natively (slower in wasm). A large document with many such formulas reaches the cap; the status bar says there was too much to check. A digit after the closing `$` is known to fail and costs nothing.

Converting a formula *between* LaTeX and Typst (tex2typst-style) is a later, separate command. Normalising changes delimiters only.

## 4. Where it applies

- **Rich editor:** both renderers inline and in blocks; clicking a formula edits its source as today ([[013]]).
- **Source editor and the native live preview:** the same parser (one Rust crate, shared), so highlighting, folding and preview agree on what is math.
- **Index and search:** formulas are indexed as math (their source), not as prose.

**As built, index and search** (2026-12-28, `packages/services/index/src/search.rs`). Only the in-memory search index changed; nothing stored, and no content id. In a Markdown file the delimiters and what they hold are taken out of the prose, and each formula is indexed twice over: its words (`\alpha` → `alpha`, also single letters and digits), marked as math, and the whole formula without white space (up to 256 bytes). So:

- a plain word finds it in prose and in formulas, as before;
- a formula in the query, with any delimiter (`$x^2$`, `\(x^2\)`), finds formulas only, the same one first however it is delimited or spaced;
- `math`, `typst` and the other words of a delimiter are found only where someone wrote them.

Code is left as prose, as before. Links are still read from the whole text, formulas included (`[[x]]` inside one is a link, as it was).
- **The website (icosahedrite):** remark-math reads `$` and `$$` only, so the normaliser's default target is what the site needs. A note written with `\(` renders in Moonkale today and on the site after normalising.

## 5. Acceptance

- A fixture note containing every form in the table renders every formula.
- "costs $5 and $10" stays text, and code spans and fences are untouched.
- Side by side: `\int_0^1 x^2\,dx` renders with KaTeX, `integral_0^1 x^2 dif x` with Typst, `x^2+y^2` with the first in `order`, and `\frac{a}{` shows the error with both messages.
- Normalising the fixture yields only `$`/`$$`, and re-reading it gives the same formulas, rendered the same.
- Saving a file without normalising leaves its bytes unchanged.

## 6. For the next slices

What search and the rest of §3 find in place (2026-12-28):

- **One parser, `packages/math`** (no I/O, builds for wasm). `find` gives every formula with its range, body range, delimiter, display flag and forced language; `Formula::text` strips container prefixes; `split_marker` reads a leading `typst `. `normalise` gives the replacements of §3 without applying them, which is what a diff view or a folder run needs.
- **Settings:** `math_settings.rs` in `packages/editors/markdown` merges the layers into the classifier's `Preference`. Answers are cached in the view (`packages/js/milkdown/src/math.ts`) by display, marker and source; `mathRedraw` forgets them.
- **Search and index** take formulas from `find` (§4). The graph's links are still read from the whole text.
- **Diagnostics** are not built: looked at on 2026-12-28 and left, because it is larger than the Rich mode fix and the search index together. What it needs:
  1. **A verdict without a Rich view.** A formula errs only when both renderers fail, and KaTeX runs only in JavaScript. The native preview already draws with it without the Rich view (`ext-api/assets/katex-renderer.js`, one eval per formula, `code-view/src/native_math.rs`), so a check can ask the same way, in batches and bounded, then send the failures to Typst (`moonkale_typst::math`; on the web `POST /api/typst/math`).
  2. **A place to put it.** Diagnostics are the language servers' (`code-view/src/lsp.rs`, one list per document URI), and `panel.rs` shows them only for a document with a language-server identity. Markdown has none. A second source of diagnostics, merged there, is needed: a contribution in `ext-api` (so the Markdown extension can provide it) or a check inside `code-view`.
  3. **Places.** `find` gives byte ranges; diagnostics need line and UTF-16 column, and must move with edits until the next check, as the server's do.
  4. Both engines (CodeMirror and Rust) then draw them as they draw a server's.
- **Rich mode** never shows the parser the source: `protect` and `restore` (`protect.rs`, P-249). A new delimiter form must survive that round trip (`every_form_is_wrapped_and_comes_back`, the fuzz target `math_delimiters`, `rich.mjs`). Where two code spans would touch (`\(a\)\(b\)`), an invisible separator keeps them apart (P-250).
- **Not covered:** names defined in `.moonkale/math.typ` are unknown to the classifier; Android has no compiler and shows a note.

Work package: WP-36 in [[Work Packages]].
