---
title: "ADR-0036 — A run is found in the output of a Moonkale terminal"
tags: [adr, runs, terminal, flow]
status: accepted
date: 2026-12-25
---
**Status:** accepted 2026-12-25 (Daniel; proposed the same day by Claude). Related: [[ADR-0035 What a running model sends]], [[ADR-0034 Run records]], [[Lenticulum Frontend Requirements]] (LT-10, LT-12), [[Security]].

## Context

[[ADR-0035 What a running model sends]] says what a program sends while it runs. It leaves open how Moonkale comes to read it, and how the flow editor knows which run is its own.

## Options

1. **A service that starts programs:** a Run button, a server endpoint for the web, a process of its own for the desktop. A second way to run commands on a server, with its own limits, switch and audit.
2. **The terminals Moonkale already has.** Everything they show passes through the window on both platforms. The user starts the program as they are used to, over `ssh` too.
3. **A socket or a file to follow.** Works for programs started elsewhere, and needs an address to agree on.

## Decision

Built this way:

1. **Option 2.** Both terminals hand what they show to `moonkale_live::LiveRuns`, one list for the window. Only lines with a message are kept. `MOONKALE_TERMINAL=0` switches it off with the terminal, and no new endpoint exists.
2. **A run belongs to a flow when it has a value for one of its blocks,** by the block's id. The newest such run is shown by itself; a list offers the others and *no run*.
3. **The values are labels over the canvas,** not part of the scene, and are never written to the document. Moving a block during a run is not disturbed.
4. **The slider goes back** over the steps kept in memory. While it stands at an earlier step, new ones do not move it.
5. **Four runs are kept** in a window. A run whose terminal closes, or in whose terminal another one begins, without an `end`, is shown as stopped.
6. What a terminal shows while it asks for a password is not read.

A Run button can come later as a shortcut that types the command into a terminal. It is of no use yet: the code generated from an RxInfer flow does not send anything.

## Consequences

- A program that a terminal shows can put numbers on the blocks of an open flow, also `cat` of a file with such lines. It can do nothing else.
- Two flows with the same block ids both show the run.
- The JSON lines are seen in the terminal among the program's other output. Hiding them there would make `cat` of such a file show nothing.
- A run killed with Ctrl+C is shown as running until its terminal closes or the next run begins there.
- Not built: values inside subsystems (a run names blocks of the outer flow), messages on wires, writing the run's record, and RxInfer's callbacks.
