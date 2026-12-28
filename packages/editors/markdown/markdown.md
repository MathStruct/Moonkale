---
title: "editor-markdown — implementation notes"
tags: [crate-notes, milestone-2]
---
Notes for `moonkale-editor-markdown` (Milestone 2). Design: [[Markdown and Typst Editor]].

Only the index-backed part exists so far: `LinksExtension` contributes a **Links** panel (home `side`, listed after the Explorer in the default layout so it doesn't steal the active tab — P-052). `LinksPanel` re-queries on active document / `graph_epoch` / source changes: `Neighbours{depth 1, Both}` on the index, then splits `Links` edges into *Backlinks* (edges into the document) and *Outgoing* (edges out of it). Unresolved targets are phantom `Page` nodes shown in amber, not clickable; files open on click. WYSIWYG (Milkdown), the block model and link completion are still design notes.

**Milestone 3 — Typst preview** (`typst_preview.rs`): while any `.typ` document is open and the platform provides `WorkspaceConfig::compile_typst`, the extension also contributes a **typst-preview** panel (home `main`). It watches the `.typ` document's text, recompiles with coalescing (one compile in flight; the latest text wins — note the `busy.peek()` in the effect, P-056) through `compile_typst(root, rel, text)` — in-process `moonkale-typst` on desktop, the `moonkale_server::compile_typst` server function on web — and renders the returned SVG pages (`dangerous_inner_html`) or the diagnostics. E2E: `packages/web/tests/e2e/typst.mjs`.

## Milestone 5 — Rich mode
`rich.rs`: `RichTextBackend` trait, `MilkdownBackend` (eval over `assets/milkdown.js`, the Crepe bundle from `packages/js/milkdown`; messages `init` / `setText` / `focus` / `destroy` and `ready` / `change` / `wikiLink`), and `RichPanel` (toolbar with Save/Reload, Ctrl+S, pushes external text changes into the view). The extension now **owns `.md` documents** (`is_markdown`; the code editor is built with `.skipping(is_markdown)`): each gets an `editor:<uuid>` tab with a **Source | Rich** toggle (`MarkdownPanel`; Source hosts `CodeEditorPanel`). Ctrl+click on `[[Target]]` in rich mode opens `Target.md` (by path, then by index label). The bundle un-escapes `\[\[` so wiki-links survive the round trip; other remark reformatting is accepted. E2E: `packages/web/tests/e2e/rich.mjs`.

## Milestone 10 (specs 012, 013)
- **Formulas**: Crepe's Latex feature is on (`throwOnError: false`); `assets/katex/` (stylesheet + 20 woff2 fonts, copied by `packages/js/milkdown/katex-assets.mjs` at bundle build) is a dx **folder asset** (`asset!("/assets/katex", AssetOptions::folder())`) linked with `StylesheetUrl`, so KaTeX's relative `fonts/…` urls resolve. Macros per folder: `.moonkale/katex.json` → `{"macros": {...}}` → `init.katexMacros`.
- **Wiki-links**: `packages/js/milkdown/src/wiki.ts` (ProseMirror plugin: decorations over the literal text, hidden brackets, click-to-follow, `[[` popup) ↔ `rich.rs` (`wikiStatus` / `wikiCandidates` down, `wikiLink` / `wikiQuery` up). Status is recomputed 300 ms after the last change (`futures-timer`) and on `graph_epoch`; follow uses `Workspace::follow_wiki(.., create = true)`. The Links panel's phantom rows have a **Create** button.
- The rich toolbar hint reads "click a [[link]] to follow it · type [[ to link a page".
- **Front matter** (spec 019): `split_frontmatter` / `frontmatter_yaml` / `join_frontmatter` in `rich.rs`; the view shows the body, the Properties bar edits the YAML; both write the same document text.

## Spec 021 (2026-09-21)
- `extension.rs`: the per-document mode is `HashMap<NodeId, bool>` of *explicit* choices; a document without one follows `settings.editor.markdown_rich` (default true — Settings → Editor). `ext-api::settings`: `EditorFile.markdown_rich`, `EditorSettings.markdown_rich`.
- `packages/js/milkdown/src/index.ts`: loading is not an edit — `entry.last` is set to Crepe's normalised markdown after `create()` with reporting suppressed, so the dirty dot appears only after a real edit (P-102). `rich.mjs` last step checks both.

## Spec 026 (2026-09-22)
`rich.rs`: the host gets `--mk-rich-size/-font/-code-font` from `settings.editor.rich_font_size/rich_font/rich_code_font`; `rich.css` applies them to `.ProseMirror` (and `pre`/`code`) — Crepe's own `--crepe-base-font-size` stays 16, headings scale in `em`. `extension.rs`: the three fields under the extension's settings.

## Milestone 16
- **No `<br />`**: Milkdown's `remarkPreserveEmptyLinePlugin` writes empty paragraphs as `<br />`; `packages/js/milkdown/src/clean.ts` drops `<br />`-only lines and collapses blank runs outside fenced code in everything the view reports (changes, `getText`, the baseline after load). `npm test` in `packages/js/milkdown` (P-140).
- **Bounded start**: the mount script waits at most ~1 s for the host element, inserts the bundle's `<script>` itself if it has not loaded after 300 ms and waits 20 s for it, and gives `crepe.create()` 20 s. A failure reaches Rust as `RichEvent::Failed`; the panel shows the reason and **Retry** (P-141).

## Milestone 18 phase 4.3
- `server.rs` — Markdown's server half (feature `server`): `compile_typst` (`POST /api/typst/compile`, was `moonkale_server::compile_typst`) compiles inside the jail on a blocking thread; `remote_typst` is the client's `CompileTypst` over it (the web client; the desktop while connected to a server). The desktop compiles in-process otherwise.
- Depends on `moonkale-code-view` (the CodeMirror component) instead of the Code extension (4.1).


WP-64 (2026-10-28): Rich Save uses the shared file.save command binding for its tooltip and hold-Ctrl badge.


WP-61 adds the rebindable `markdown.toggleMode` command for the Obsidian
preset's Ctrl+E, preserving the existing per-document Source/Rich choice.
Links-panel file middle clicks use guarded background loading.


WP-63 (2026-10-28): panel actions use `icons::ToolbarActions` for the Simple/Detailed density and the extension’s user-selected chrome. Secondary controls stay reachable through a flat ⋯ disclosure. Terminal session tabs and document/query content remain navigation/content. See [[ADR-0027 Simple by default]].

## P-249: delimiters kept on save

Rich mode gets the body through `moonkale_math::protect` and its changes go through `restore` (`rich.rs`). Formulas in forms Milkdown does not write back show as code. A note that cannot be given back exactly shows a notice, and Rich mode's edits to it are not taken. E2E: the P-249 step of `rich.mjs`.

## WP-36: formulas in Rich mode

Inline formulas and formula blocks (`latex` and `math` code blocks, and the wrapped forms of P-249, which `moonkale-math` reads) are drawn by KaTeX or as a Typst SVG, per formula. The view (`packages/js/milkdown/src/math.ts`) tries KaTeX and sends the formula with its error, if any; `src/math.rs` classifies it (`moonkale-math`), compiles what Typst should draw, one request in flight holding up to 64 formulas, and answers KaTeX, SVG, error (both messages on hover) or a note when no compiler is reached (then KaTeX draws what it can). Compiles go through `Runtimes::math`: `moonkale_typst::math` in process on the desktop, `POST /api/typst/math` for the web and a connected desktop. No file is read for a formula; the folder's `.moonkale/math.typ` is sent as text. Android has no hook and shows the note.

The classifier does not know names the preamble defines: a formula using only such a name reads as LaTeX. Mark it (`$typst …$`) or use any Typst signal.

A wrapped formula in a line is drawn in place of its code (a click shows the source); a `math-raw` block shows its source and the drawing below. The invisible mark of a wrapped formula is put back when an edit removes it. An alt text with a formula is kept as written.

**Settings** (`order`, `force`): `src/math_settings.rs` merges the settings files, `.moonkale/markdown.json` and the front matter into the classifier's `Preference`; a change sends `mathRedraw` to the open view. **Normalise math** (`markdown.normaliseMath`, `markdown.normaliseMathBackslashes`; `src/normalise_command.rs` over `moonkale_math::normalise`) rewrites the active document's delimiters as one reviewed edit. Both: [[Math Delimiters and Renderers]].
