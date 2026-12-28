---
title: "Backlog Code Editor"
description: "Open work packages: The code editor and math."
tags: [planning, backlog]
---
Part of [[Backlog]], whose conventions (columns, picking, closing) apply.

| id | task | status | needs | size | priority | source | touches | done when |
|---|---|---|---|---|---|---|---|---|
| WP-36 | **Math, the rest:** every delimiter form is kept and drawn with KaTeX or Typst in the rich editor. The settings and the normaliser are built. Left: P-250, and formulas in index, search and diagnostics | partial | — | M | medium | [[Math Delimiters and Renderers]] (Daniel, 2026-10-14) | `packages/math`, `editors/markdown`, `packages/js/milkdown`, the native preview, `fuzz/` (a target for the normaliser) | the acceptance list in the spec |
| WP-43 | **Multibuffers over nodes:** one editable buffer of excerpts from files, rows and code-graph definitions | proposed | WP-03 | L | low | [[Editor Prior Art (Obsidian, VS Code, Zed)]] (2026-10-14) | `code-view`, the code editor | references to a symbol edited in place across three files |
