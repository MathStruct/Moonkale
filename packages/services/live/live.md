---
title: moonkale-live — crate notes
tags: [crate-notes, runs, julia]
---
Notes for `moonkale-live` (WP-38, [[ADR-0035 What a running model sends]]): a running model as Moonkale sees it. No I/O of its own, no clock. Used by nothing in the app yet.

- `message`: the lines (`Message`), and `Number`, which reads `"NaN"` and `null` as NaN.
- `live`: `Live::feed` takes bytes cut anywhere and returns what they changed. It keeps a window of steps and the state before it; `at(n)` is the state at any step of the window.
- `record`: `Recorder` turns changes into the run's record (`moonkale_state::runs`). Call `write` as often as you like, it writes once a second; `finish` writes the rest.

The sender is `Moonkale.jl` in `MathStruct/moonkale-julia`. Both together: `julia --project=Moonkale.jl Moonkale.jl/examples/chain.jl | cargo run -p moonkale-live --example watch`. No CI job runs the two against each other.
