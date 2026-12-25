---
title: moonkale-live — crate notes
tags: [crate-notes, runs, julia]
---
Notes for `moonkale-live` (WP-38, [[ADR-0035 What a running model sends]]): a running model as Moonkale sees it. No I/O of its own, no clock.

- `message`: the lines (`Message`), and `Number`, which reads `"NaN"` and `null` as NaN.
- `live`: `Live::feed` takes bytes cut anywhere and returns what they changed. It keeps a window of steps and the state before it; `at(n)` is the state at any step of the window.
- `record`: `Recorder` turns changes into the run's record (`moonkale_state::runs`). Call `write` as often as you like, it writes once a second; `finish` writes the rest.
- `runs`: `LiveRuns` is the window's list of runs, `Tap` finds them in one terminal's output ([[ADR-0036 A run is found in a terminal]]). Both terminals feed it, the flow editor reads it (`Workspace::shared_state`). `changed` waits for the next change, without a timer. `Recorder` is used by nothing in the app yet.

The sender is `Moonkale.jl` in `MathStruct/moonkale-julia`. Both together: `julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl | cargo run -p moonkale-live --example watch`. No CI job runs the two against each other.
