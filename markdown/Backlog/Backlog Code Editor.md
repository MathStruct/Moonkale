---
title: "Backlog Code Editor"
description: "Open work packages: The code editor and math."
tags: [planning, backlog]
---
Part of [[Backlog]], whose rules apply. Size: **S** is about one session, **M** two to four, **L** many (split before starting). "Touches" lists the crates or areas changed; ★ marks a hot spot ([[Work Packages]]).

| WP | What | Touches | Depends on | Size | Done when |
|---|---|---|---|---|---|
| 43 | **Multibuffers over nodes** ([[Editor Prior Art (Obsidian, VS Code, Zed)]]): one editable buffer of excerpts from files, rows and code-graph definitions | `code-view`, the code editor (codex's lane) | 03 | L | references to a symbol edited in place across three files |
| 36 | **Math: any delimiter, LaTeX or Typst per formula, a normaliser** ([[Math Delimiters and Renderers]]) | a shared math parser (library), `editors/markdown`, `packages/js/milkdown`; the native preview, `fuzz/` (a target for the normaliser) | — | M | the acceptance list in the spec |
