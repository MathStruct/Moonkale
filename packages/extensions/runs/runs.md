---
title: moonkale-ext-runs — crate notes
tags: [crate-notes, runs]
---
Notes for `moonkale-ext-runs` (WP-38, [[ADR-0037 Runs are recorded by an extension]]): the records of the runs that terminals show. Opt-in.

- `record`: `Recording`, the extension's `background` element. It switches `LiveRuns::keep_news` on, feeds a `moonkale_live::Recorder` per run and writes its batches to `Workspace::host_state`. A write that fails is tried again after five seconds; a run that is over is given up after ten failures.
- `keep`: list, parts, pin, delete and `tidy` (lost runs, the newest 100) over the asynchronous store. The rules themselves are in `moonkale_state::runs`.
- `panel`: the side panel `runs`. *Show on flow* and *Compare on flow* read a run's series and put it into `LiveRuns`, which the flow editor reads; deleting a run takes it off. A run is pinned or deleted only when it is over, because an open run's head belongs to its writer. The list is read again when a run of this window begins or ends, not when another window's does.

Tested by `flow-live.mjs`.
