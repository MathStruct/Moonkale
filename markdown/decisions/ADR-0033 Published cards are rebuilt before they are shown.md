---
title: "ADR-0033 — Reviews take the published cards, and rebuild their HTML before showing it"
tags: [adr, learning, security]
status: accepted
date: 2026-12-24
---
**Status:** accepted 2026-12-24 (Daniel; proposed the same day by Claude, WP-80). Related: [[Security]], [[Internal State]], [[ADR-0014 One store for internal state]], [[Extension Catalogue]]. The formats and the dates are Q-SPEC-003 of `MathStruct/Icosahedrite`, shared with the learning app (learning.mathstruct.org).

## Context

The MathStruct sites publish their flashcards and exercises as files: a list, one file per page with each item's front, back and hints as finished HTML, and decks. The learning app asks them and keeps the history as events. Daniel (2026-12-23): Moonkale reviewing the same cards "would be good". The two share formats, not code.

Two things had to be chosen: where the cards come from, and how HTML from another host is shown in a window that can write files (on the desktop, script in the webview reaches the app).

## Options

1. **Published files, rebuilt from an allow-list** (chosen). Ids and hashes are the app's, so a history moves between the two unchanged. Works without the vault. Needs a parser for HTML, and a network.
2. **The markdown of an open vault.** No network and no foreign HTML. But the ids, the hashes, the gaps and what counts as an item are made by the engine's build; Moonkale would need a second implementation that agrees with it exactly, or the history would not match.
3. **Published files in a sandboxed frame.** No parser. But a frame has its own keyboard focus, height and styles, needs a channel for them, and a sandbox behaves differently in the three webviews.
4. **A sanitizer crate** (`ammonia`, with `html5ever`). Well tested, and about 20 more crates in every build, wasm included, for HTML that one engine writes.

## Decision

1. **Cards come from the published files**, from a fixed list of sites on `mathstruct.org`. No address is typed, or read from a file.
2. **Their HTML is never shown as it came.** `moonkale_learning::html::rebuild` reads it tag by tag and writes a new text of known elements with known attributes of known form: balanced, every value quoted, every text escaped. Scripts, styles, frames, forms, ids and handlers are left out; an image becomes a link; links are `http(s)` only.
3. **The dates are computed here** by the rules of Q-SPEC-003 §7, in about 40 lines rather than by the `fsrs` crate, which brings a machine-learning framework for fitting parameters that the specification fixes. The app's file of histories is a test of this crate.
4. **The history is this device's**: one row per event in the client-local store. It goes to and from the app as the app's file. Nothing is synchronised by itself.
5. **The extension is opt-in** and asks for `network`. It makes no request before a collection is chosen or the list is opened.

## Consequences

- A new element in the engine's output is left out here until the allow-list has it. `tests/corpus.rs` says what a built site loses: of the CT-ML Wiki's 484 items, only the buttons of its code tabs, whose names are written above each tab instead.
- The sites are built with KaTeX 0.16 and Moonkale has 0.18, which renamed 19 classes. The rebuilder writes both names. A later KaTeX here has to be compared again.
- Images and the site's own drawings that need its stylesheet look plainer than on the site. No published item has an image today.
- Program cards (Q-SPEC-003 §8) are left out, as §8.3 asks.
- In a browser the history shares `localStorage` (about 5 MB for the whole app) with Moonkale's other state. That is some thousands of answers; a write that fails is reported and the answer does not count. A long history belongs on the desktop or in the app until the web build has a larger store.
- Two windows open at once each see the other's answers only after a restart. Nothing is lost, since events are united by id.
