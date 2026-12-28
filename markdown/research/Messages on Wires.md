---
title: "Messages on wires — a design for drawing a run's messages"
description: "Proposal for the second part of WP-38 (LT-12, LT-13, LT-19): how a running model names a message, what the flow editor draws on a wire, and how much a run may send."
tags: [research, runs, lenticulum, design]
status: accepted
---
**Status:** accepted 2026-12-27 (the orchestrator), with both open points as proposed, and built the same day with a limit of 100 labels at once, the rest counted (`editors/flow/src/messages.rs`, `flow-messages.mjs`). It builds on [[ADR-0035 What a running model sends]], which already has `edges` in a step, keyed `from>to`, and keeps them in memory but not in records. Requirements: [[Lenticulum Frontend Requirements]] LT-10, LT-12, LT-13, LT-19.

## What is sent

As today, in a `step`, only what changed:

```json
{"moonkale":"step","n":4,"edges":{"x>f":{"mean":1.8,"var":0.99},"f#prior>x":{"mean":0.0,"var":4.0}}}
```

A message is a distribution's parameters, as for a belief. A number that is no number is sent as `"NaN"`: where it began matters (LT-19).

## How a message is named

`sender>receiver`. The key names **the message's direction, not the wire's**: on an undirected wire of a factor graph, `x>f` and `f>x` are the two messages that cross it, and both are kept.

- Each end is a block path as in `nodes` (`x`, `sub_1/f`).
- Where two wires join the same two blocks (two channels of a factor on one variable), an end may add its port: `f#prior>x`. A key without a port means the only wire between the two; with several, it is drawn on none and counted, so that nothing is shown on the wrong wire.
- A message across a subsystem's boundary names its real ends (`x>sub_1/f`). It is drawn on the outer wire into `sub_1` when the subsystem is closed, and on the wire from the boundary pin to `f` when it is open.
- Old keys, `from>to`, read as before. `#`, `>` and `/` do not occur in the ids the editor makes; a hand-written id that has one cannot be named.

## What is drawn

- A label at the middle of a wire, one line per direction: an arrow towards the receiver and the value, written as a belief is (`1.800 ± 0.995`).
- **Not on every wire at once.** By default the labels of the selected wires and of the wires of a selected block. A switch in the run bar shows all of them, off at first: on a graph of some hundred wires they hide the graph.
- A wire with a message that is no number is marked in the theme's error colour whether or not its label shows: the label's border and text, or a dot at the wire's middle where there is no label.
- With the switch on, at most 100 labels are drawn, the selected wires first; the bar says how many are left out. A label lists at most four messages.
- The scrub cursor applies, and *Compare with* puts the other run's message under the first one, as for beliefs.
- The run plot offers a message's numbers as values (`x>f.mean`) next to the blocks'.

It needs a position for a wire's middle, which the panel can compute from the two ports the graph engine already places; no change to the engine.

## How much a run may send

The limits of ADR-0035 §7 and §8 stay: 1 MiB a line, 200,000 numbers in the state, 4,096 steps or 8 MiB in memory. A flooding schedule sends two messages per wire and step, so messages fill the window long before beliefs do, and fewer steps can be gone back to. Therefore:

- **The program sends no messages unless asked.** `Moonkale.jl` gets a setting: none (the default), all, or every k-th step.
- Moonkale adds no new limit. The run bar says when values were refused or when the window no longer reaches the run's start, which it can count already.
- **Records still keep no messages.** A record has 64 series; a graph's messages would fill them at once and push out the beliefs. Going back over messages works while the window holds the run. Keeping them needs the trace file of ADR-0035 §8, which is a step of its own.

**The generated `model.jl`** (Lenticulum) sends every message without being asked (2026-12-28, [[Julia and Lenticulum]]): the setting above is `Moonkale.jl`'s, and it is not built.

## Not in this design

Stepping a schedule message by message and breaking on a condition (LT-19) is the message debugger, and a schedule drawn as an overlay (LT-11) comes with it.

## Open points, both decided as proposed

- Whether the port after `#` is the port's name (proposed, readable and stable in the file) or the wire's id.
- Whether direction of edges in the flow model (WP-09a) changes which arrow is drawn: no is proposed, a message's direction comes from its key alone.
