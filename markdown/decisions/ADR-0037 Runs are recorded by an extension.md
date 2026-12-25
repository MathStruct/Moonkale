---
title: "ADR-0037 — Runs are recorded by an extension that is off at first"
tags: [adr, runs, state, extensions]
status: accepted
date: 2026-12-25
---
**Status:** accepted 2026-12-25 (Daniel; proposed the same day by Claude). Built this way. It fills in what [[ADR-0034 Run records]] left open. Related: [[ADR-0036 A run is found in a terminal]], [[Internal State]], [[Security]], [[Lenticulum Frontend Requirements]] (LT-13).

## Context

[[ADR-0034 Run records]] says what a run's record is. [[ADR-0036 A run is found in a terminal]] says how a window comes to know of a run. Open were: who writes the record, where it goes in the web build, when an open run counts as lost if several windows and browsers use one store, and how many runs are kept.

## Options

**Who writes.**

1. The terminals or the flow editor. Then the record depends on which panel is there.
2. The shell, always. Everybody's runs are stored without being asked.
3. **An extension of its own,** with the list of runs as its panel. It needs one new thing in the contract: work without a panel.

**Where, in the web build.**

1. The browser's storage. It holds a few megabytes; one run can need more.
2. **The server's store,** as ADR-0034 meant. The server so far lets a client reach a table only under the id of a folder that is open, and a run belongs to a session.

**When a run is lost.**

1. ADR-0034's list of living processes. Nobody has that list when a server's store is used by several browsers.
2. **The writer says every 30 seconds that it is there.** After five minutes of silence the run is lost.

## Decision

1. **The extension *Runs* (`moonkale-ext-runs`) records, and is off until it is switched on,** like the flow editor whose runs it keeps. When on, it records every run a terminal shows, from the run's beginning; one that had already begun is left out. Switched off, it stops; what was recorded stays.
2. **`Extension::background`** is the new part of the contract: an unseen element that the shell mounts once per window while the extension is on.
3. **The record goes to the store of the folder's host** (`Persistence::host`): this machine's, or the server's. The server lets clients reach the three run tables under any session id, and never without one.
4. **A run has `seen_ms`,** when it was last written. `SILENT_MS` (five minutes) after it, an open run is shown as stopped without an end, and the next run's beginning writes that down. If the writer comes back (a laptop that slept), it opens the run again by writing.
5. **The newest 100 runs of a session are kept,** with those that are pinned or running, and those that a kept one was derived from. The rest goes when a new run begins. The panel says so.
6. **Which flow a run came from is left empty.** The program does not say it, and a guess would stand in the record as a fact. The series carry the blocks' ids.
7. **A second between writes, and longer for much:** on average at most 256 KB a second. The end is written at once.

## Consequences

- The clients of one server see the runs of each other's sessions with the same id. *Default* has the same id everywhere. That is one user's work on two machines; a server for several people needs accounts first, as for the entity log.
- What a run prints that is no message is not in the record: ADR-0036 reads only the lines with a message. Its own `log` messages are.
- Parameters are stored as the program sends them. A program that sends a secret as a parameter puts it into the store.
- If the window closes during a run, the record ends there and is lost after five minutes, though the program may go on.
- Not built: values of a recorded run on its flow, two runs side by side (LT-13), a plot of a series (WP-40), the number of runs as a setting.
