---
title: "ADR-0038 — One Datalog engine for Sophia's store and Moonkale's graph"
tags: [adr, datalog, sophia, layering]
status: accepted
date: 2026-12-27
---
**Status:** accepted (2026-12-27, the orchestrator, with the first slice of WP-20). Related: [[ADR-0029 Sophia stores the code graph]], Sophia SPEC-007, [[Use Cases]] (LT-24 to LT-29), WP-20, WP-45.

## Context

WP-20 wants rules and queries over any graph source: the folder index, a database, an e-graph's neighbours. Sophia has a Datalog engine already (`sophia-query`: syntax, stratification, magic sets, a native executor with limits). It reads its facts from a Sophia store through `ReadTx`, and its base relations are a closed list of eight store relations. A Moonkale graph source is no store, and `sophia-query` brings `sophia-store` with its database drivers, which the `sophia` feature keeps out of a default build.

A second engine would be a second language to learn and to keep right.

## Decision

1. **One engine, in a new crate `sophia-datalog`** (`sophia/crates/`): the IR, syntax, checks, planner, magic-set rewrite and native executor. It depends on `sophia-hash` only.
2. **The facts are a parameter.** A schema is a type that implements the trait `Schema`: the base relations, each with its name, the sorts of its columns and the columns it can be probed by; a query is typed over it. A trait `Relations` gives the tuples: a scan of a relation, a probe by one column, and a read by prefix where the schema offers it. The executor is generic over it, not `dyn`, and keeps the memo, the limits and the anti-join sets itself.
3. **A schema has a versioned name**, which a saved query carries. Sophia's stays `store-base-v0` with its relation names, so no query id changes. Moonkale's is `graph@1`:

   | relation | columns |
   |---|---|
   | `node` | node, kind |
   | `label` | node, text |
   | `key` | node, native key |
   | `edge` | from, to, kind |
   | `prop` | node, name, text |
   | `num` | node, name, integer |

   A kind is a constant in its column. Floats have no sort and are not offered. `prop` and `num` hold what a source shows of a node; a secret is never a property.
4. **`sophia-query` stays** what Sophia's callers see: it gives the store schema, implements `Relations` for `ReadTx`, keeps the canonical form and ids, the SQL lowering, the bounded worker, records and the result cache, and re-exports the rest.
5. **Moonkale's half is `moonkale-graph-query`** (`packages/services/graph-query`): it turns a source's answer to `All` into `graph@1` facts and answers `Query::Text` in the dialect `datalog`. It runs where the source is.
6. **Layering:** a Moonkale crate that is no driver and no application may depend, without the `sophia` feature, on no Sophia crate but `sophia-datalog` and `sophia-hash`. `tools/check-deps.py` holds this. The reason it may depend on these two at all: they are a language and a hash, with no store and no driver behind them.

## Bounds

The input is at most 100,000 nodes. Over a graph that was cut there, a query with `not` or an aggregate is refused, because its answer would be wrong and not only short; any other answer is marked as over a part. A run has a limit of rows, steps, derived tuples, estimated bytes and time, and can be cancelled. In the browser the executor runs on the page's thread, so its deadline there is about one second, and the clock is the page's (`std::time::Instant` does not work on `wasm32-unknown-unknown`).

## Consequences

- A change in `sophia-datalog` affects Moonkale; CI's change detection says so.
- Sophia's language gains a second user, so a change of its syntax is a change of saved graph queries.
- The result lifts to the nodes named in id columns and the source's edges among them. Edges a rule derives are not drawn yet (WP-45's derivation graphs will need them).
