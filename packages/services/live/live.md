---
title: moonkale-live — crate notes
tags: [crate-notes, runs, julia]
---
Notes for `moonkale-live` (WP-38, [[ADR-0035 What a running model sends]]): a running model as Moonkale sees it. No I/O of its own, no clock.

- `message`: the lines (`Message`), and `Number`, which reads `"NaN"` and `null` as NaN. A node's key may be a path, `sub_1/x`, for a block inside a subsystem; an edge's key is `sender>receiver` (`ends`).
- `live`: `Live::feed` takes bytes cut anywhere and returns what they changed. It keeps a window of steps and the state before it; `at(n)` is the state at any step of the window.
- `record`: `Recorder` turns changes into the run's record (`moonkale_state::runs`). Call `write` as often as you like: it gives a batch once a second at most, seldom when much is written, and at once when the run is over. `write_again` after a batch that did not arrive.
- `past`: `Past` is a record read back, with the values at a step. `LiveRuns::put` places one where the flows show it (`Slot::Shown`) or where it is compared with (`Slot::Compared`).
- `curve`: one value of a run over its steps (`Live::curve`, `Past::curve`), for plotting (WP-40).
- `runs`: `LiveRuns` is the window's list of runs, `Tap` finds them in one terminal's output ([[ADR-0036 A run is found in a terminal]]). Both terminals feed it, the flow editor reads it (`Workspace::shared_state`). `changed` waits for the next change, without a timer. `cursor` and `set_cursor` hold the step each run is gone back to, so the flow's slider and the run plot move together. `keep_news` and `news` tell what every run did, for `moonkale-ext-runs`, which records ([[ADR-0037 Runs are recorded by an extension]]).

The sender is `Moonkale.jl` in `MathStruct/moonkale-julia`. Both together: `julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl | cargo run -p moonkale-live --example watch`. No CI job runs the two against each other.
