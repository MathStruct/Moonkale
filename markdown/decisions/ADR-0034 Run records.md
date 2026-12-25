---
title: "ADR-0034 — A run is a record of the session, in three tables"
tags: [adr, runs, state, lenticulum]
status: accepted
date: 2026-12-25
---
**Status:** accepted 2026-12-25 (Daniel; proposed the same day by Claude). It fills in what [[ADR-0025 Sessions are the outermost state]] and [[ADR-0026 Memory and the store]] left open for run records. [[ADR-0037 Runs are recorded by an extension]] (proposed) says who writes the records and changes how a lost run is found (6). Related: [[Lenticulum Frontend Requirements]] (LT-10 to LT-15), [[Workflow Automation (n8n, Windmill)]] (WF-02, WF-03), [[Internal State]].

## Context

- Three things need the same record: a Lenticulum or RxInfer run (LT-13), a workflow's run (WF-02) and a task. [[Core and Extensions]] puts it in the core platform.
- ADR-0026 says a run's metadata goes into the state store, the live stream is a ring buffer in the run, the record keeps a **downsampled series**, and the full trace is a file beside the run. It does not say how a series is made smaller.
- ADR-0025 left open whether a run belongs to the session or to its source, and proposed the session.

## Options

1. **One row per run,** everything in it. Simple, but a list of runs reads every log and series, and each value that arrives rewrites the whole.
2. **Three kinds of rows:** the head, the steps, the series.
3. **Files in the folder** (`.moonkale/runs/`). They travel with the folder, but a run without a folder has no place, and Daniel decided against state in files (ADR-0025).

For the series: keep every n-th value (loses the spike that matters); keep the last values (loses the beginning); or keep each stretch's smallest, largest and last value.

## Decision

Built this way in `moonkale-state` (`runs.rs`), used by nothing yet:

1. **Option 2.** `runs` (key: session, run id), `run_steps` (… and the step's number) and `run_series` (… and the name). The id has the start time in its high half, so runs sort by time.
2. **A run belongs to its session** and names its source and document.
3. **What a run was started with is not changed afterwards:** the model's content hash, parameters, data bindings, environment, seed, and the run it was derived from. `differences` compares exactly these for two runs. Outputs are files of the source; the record has their path and hash.
4. **Secrets by name only.** Whoever starts a run puts the names of the secrets it uses into `secrets` and no value into `params`. The record cannot check that.
5. **A series has at most 1024 buckets** of equally many values, each with its smallest, largest and last value. When they are used up, neighbours are joined. A spike stays visible in a run of any length; a scrubbed value is exact up to 1024 values and then its bucket's last one. The first step with a value that is no number is kept, because that is where a divergence began (LT-19).
6. **How a run ended is written once.** A run still marked as running whose process is gone is **lost**, not failed: nobody knows how it went on.
7. **Nothing is deleted by itself.** `prune` keeps the newest runs, those that are pinned or running, and those that a kept run was derived from. Whether and when to call it is a setting to come. The user's files are never deleted with a record.

## Consequences

- The caller writes at most once a second (ADR-0026); the store does not buffer.
- The number of runs kept by default is open. A run costs some kilobytes; a series at most about 130 KB.
- A server's runs are in the server's store, as conversations are. This is not built.
- Next in WP-38: `Moonkale.jl` sending a run's state, the live source with its ring buffer, then drawing and scrubbing on the graph.
