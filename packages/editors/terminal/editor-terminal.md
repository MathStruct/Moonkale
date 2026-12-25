---
title: "editor-terminal — implementation notes"
tags: [crate-notes, milestone-3]
---
Notes for `moonkale-editor-terminal` (Milestone 3). Design: [[Terminal]]; JS side: [xterm PROTOCOL.md](https://github.com/MathStruct/Moonkale/blob/master/packages/js/xterm/PROTOCOL.md).

- `TerminalExtension` contributes the **terminal** panel (bottom tile of the default layout) and handles `Command::NewTerminal` — from View → New Terminal, Ctrl+`, the panel's `+`, or the Explorer's `>_` ("new terminal here", which sets `ws.terminal_cwd` first).
- `TerminalPanel` shows one tab per session with close buttons; sessions live in ROOT signals so docking the panel elsewhere does not kill shells.
- `SessionView` mounts `window.moonkale.xterm` in a deterministic element (`mk-term-<session>`) from `onmounted`, pumps `Output` chunks to `xterm.write` (base64 → bytes; batched per frame in JS), forwards `onData` to the backend and `onResize` to `resize`. Ctrl+click asks JS for the row text plus neighbours (`lineAt`), runs `links::find`, and opens the file via `ws.open_relative_path`.
- Web: the backend is `moonkale_server::RemoteTerminal` (websocket `/api/terminal`); desktop: `PtyBackend` in-process.

E2E: `packages/web/tests/e2e/terminal.mjs` (prompt appears, `echo` output, second tab, close, Ctrl+click on `src/main.rs:1:4` opens the file — the click is dispatched synthetically, see P-055).

## Milestone 4
**Trace → Graph** button in the tab bar: bumps `Sessions::trace_tick`; the visible `SessionView` asks JS for the whole buffer (`allText`), `moonkale_trace::parse`s it and adds a `TraceSource` per trace to the workspace (the Graph panel switches to it). Status bar reports "No stack trace … found" otherwise.

## Milestone 11
`TerminalPanel` adopts sessions pushed through `Workspace::adopt_terminals` (the `ssh` of a remote folder, a `TeeBackend`): they become tabs like any other and are activated, so `ssh`'s prompts are answered where they appear. The workspace also dispatches `ShowPanel("terminal")`, so a closed panel comes back first.


WP-63 (2026-10-28): panel actions use `icons::ToolbarActions` for the Simple/Detailed density and the extension’s user-selected chrome. Secondary controls stay reachable through a flat ⋯ disclosure. Terminal session tabs and document/query content remain navigation/content. See [[ADR-0027 Simple by default]].


Overview previews use the relay's bounded plain-text tail, with ANSI/control
sequences removed before `preview::text` applies its line/character limits.
The native terminal already reads its parsed screen. See the terminal service's
crate note for bounds and regression tests.


WP-71: Accessible localized password marker, private overview, confirmed paste, per-session Pause sharing in the overflow and terminal.pauseSharing palette command. JS reports input only to its owner backend; trace extraction refuses private mode. Relay shared tails exclude private/paused output and clear across transitions.

WP-38 (2026-12-25): what a session shows also goes to `moonkale_live::LiveRuns`, which finds running models in it ([[ADR-0036 A run is found in a terminal]]). Not while the terminal asks for a password.
