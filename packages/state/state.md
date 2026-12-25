---
title: "state — implementation notes"
tags: [crate-notes, milestone-18]
---
Notes for `moonkale-state` (Milestone 18 phase 3). Design: [[Internal State]], [[ADR-0014 One store for internal state]].

The **interface** of the store for Moonkale's own state, with no engine (those are in `moonkale-state-stores`), so `moonkale-ext-api` can depend on it.

- `lib.rs` — `StateStore { get, scan(prefix), write(Batch) }`, `Batch`/`Op` (serde, so a batch can travel), `Entries`, `Durability` (`Durable` = fsync per commit, `Relaxed` = survives a killed process), `StateError`.
- `key.rs` — `Key`: string, `u64` and `u128` parts, encoded so byte order is part order (`0x00` escaped as `0x00 0xFF`, strings end in `0x00 0x01`, numbers big-endian); `Key::reader` reads parts back.
- `record.rs` — `Record { TABLE, VERSION, migrate }`, versioned JSON envelopes `{"v", "data"}` (older versions migrate, newer ones are refused; the current version is decoded straight into its type — through `serde_json::Value` a `u128` became a float, P-149), `Typed`, `encode`/`decode`/`put_in`.
- `tables.rs` — the tables and their key layouts (settings, layout, agent_sessions, events, snapshots, projects, index).
- `memory.rs` — `MemoryStore` (tests; the simplest form of the contract).
- `testing.rs` — the **conformance suite** (`conformance`, `persistence`) every backend runs.
- `copy.rs` — `copy(from, to, tables)`: moving a store to another engine.

In use since phase 5.2: the layout record (`ext-api::settings::LayoutRecord`) through `Persistence::state`. Since phase 5.10: the entity log (`ext-api::workspace::EventRecord`, table `events`, key `str(folder id) · u128(event id)`) through `Persistence::host`.

WP-56 adds `recovery`: versioned snapshots keyed by source/path/base version, conservative path admission, encoded-byte accounting and oldest-change eviction. `Budgets::platform` is shared by recovery, index and preview caches; ADR-0026 records defaults.

WP-46 adds named `sessions` metadata, `session_sources` membership and
`session_state` selection. The schema remains the backend-independent atomic
batch contract. Layout/recovery keys gain a session prefix; entity events stay
per source. `session_bundle` bounds explicit versioned JSON imports to 4 MiB
and serde's default nesting limit; it is covered by the standalone fuzz target.

WP-38 adds `runs`: the records of runs (ADR-0034, proposed) in three tables, `runs`,
`run_steps` and `run_series`. `Runs` reads and writes those of one session; `Series`
keeps a measured number in at most 1024 buckets with their smallest, largest and last
value; `differences` says what two runs were not started with alike. Nothing in the app
writes a run yet.
