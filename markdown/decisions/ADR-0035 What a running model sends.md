---
title: "ADR-0035 — A running model sends one JSON line per change"
tags: [adr, runs, julia, lenticulum]
status: accepted
date: 2026-12-25
---
**Status:** accepted 2026-12-25 (Daniel; proposed the same day by Claude). It settles the form of what [[Julia and Lenticulum]] called "JSON lines over a local socket, later binary". Related: [[ADR-0034 Run records]], [[ADR-0026 Memory and the store]], [[Lenticulum Frontend Requirements]] (LT-10, LT-12, LT-13, LT-19).

## Context

- A Julia program (RxInfer, Lux, later Lenticulum) runs outside Moonkale. Moonkale wants to draw its state while it runs, to go back over the last steps, and to keep a record.
- The program also prints: warnings, progress bars, whatever its packages say.
- Both sides change at different times: `Moonkale.jl` lives in `MathStruct/moonkale-julia`.

## Options

1. **JSON lines on standard output,** between the program's other output.
2. **JSON lines over a socket** only. Clean, but a port or a path has to be agreed on, on Windows and over SSH too, and a program started by hand shows nothing.
3. **A binary format.** Smaller and faster, but needs a package on both sides and cannot be read by a person.

What a step carries: the whole state (simple, but a model of 10,000 variables sends them all each time), or **what changed**.

## Decision

Built this way in `packages/services/live` and in `Moonkale.jl`; nothing in the app uses it yet.

1. **Option 1.** A message is a line that begins with `{"moonkale":`. Everything else is the run's log. A message may stand behind text without a line's end, as a progress bar leaves it. The same lines can go through a socket later.
2. **Five messages:** `start` (once: version, kind, title, parameters, environment, seed, the model's hash), `step`, `log`, `output` (a file it wrote) and `end` (`ok`, or a message). A stream that stops without `end` is a **lost** run.
3. **A step says what changed at step `n`,** and `n` never goes back: `scalars` of the whole run, `nodes` by the block's id in the flow, `edges` by `from>to`, each with named numbers (`mean`, `var`, `energy`). A distribution is its parameters; a vector is one number per entry (`mean[2]`).
4. **NaN and infinity** are `"NaN"`, `"Inf"`, `"-Inf"` or `null`: JSON has no number for them, and where they begin matters (LT-19).
5. **Which document** a run came from is said by Moonkale, not by the program.
6. **A new field keeps the version; a changed meaning raises it.** Unknown fields are ignored. A newer version than Moonkale knows is refused.
7. **The program is not trusted.** A line has at most 1 MiB, a name 256 bytes, the state 200,000 numbers. What does not fit is dropped and counted, and the run goes on.
8. **In memory** Moonkale keeps the last 4,096 steps or 8 MiB of lines, and the state before them, so each of these steps can be shown whole. **The record** keeps at most 64 series, half of them open to nodes, and is written at most once a second. Messages on edges are not recorded. A full trace is still a file beside the run and not built.

```json
{"moonkale":"start","v":1,"kind":"rxinfer","title":"chain","params":{"rate":0.1},"environment":{"julia":"1.13.4"},"seed":7}
{"moonkale":"step","n":1,"scalars":{"free_energy":3.2},"nodes":{"x":{"mean":1.8,"var":0.99}},"edges":{"f>x":{"mean":1.8}}}
{"moonkale":"end","ok":true}
```

## Consequences

- Any language can send these lines with a print statement.
- A program can print a line that looks like a message. It is the user's own program, and a message can only change what is shown of its own run.
- `params` are kept as they were given. A program must not put a password there ([[ADR-0034 Run records]] §4); nothing can check it.
- Tried with Julia 1.13.4 without RxInfer: a step with ten nodes took about 0.09 ms to send. RxInfer's callbacks are still to be connected.
- Next: the run is started from the flow editor (WP-10) or found by it, then its state is drawn on the graph and scrubbed.

## Amendment 2026-12-27: blocks inside subsystems (WP-38)

A key of `nodes` may be a **path**: the ids of the subsystem blocks from the flow down to the block and the block's own id, joined by `/`. `sub_1/x` is the block `x` of the subflow that the block `sub_1` renders.

- The path names **blocks, not subflows**: two blocks may render the same subflow, and each has its own values.
- A key without `/` means what it meant, so older messages and records read as before. The version stays 1 (§6).
- A record's series is named `sub_1/x.mean`, by the same path.
- A closed subsystem shows nothing of what is inside it; what a subsystem as a whole has, a program may send under its own id.
- `edges` are named below.

## Amendment 2026-12-27: how a message is named (WP-38)

A key of `edges` is `sender>receiver` (§3 wrote `from>to`; it is the message's direction, not the wire's). Each end is a block path as in `nodes`, and may add `#` and the port's name (`f#prior>x`) where two wires join the same two blocks. A key that fits several ways through the wires is drawn on none and counted. Old keys read as before; the version stays 1. Messages are still not recorded (§8). The design is [[Messages on Wires]].
