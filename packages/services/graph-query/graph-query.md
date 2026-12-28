---
title: "graph-query — implementation notes"
tags: [crate-notes, datalog]
---
Notes for `moonkale-graph-query` (WP-20). Design: [[ADR-0038 One Datalog engine for Sophia and the graph]]. In the app it is the query dialect `datalog` ([[Table Editor]]).

## What it does
`query_source(source, text, limits, cancel)` asks a source for `Query::All`, turns the answer into facts of `graph@1` and runs `text` on `sophia-datalog`; `answer(graph, …)` does the same for a graph already read. Text is Sophia's Datalog syntax over these relations:

| relation | columns |
|---|---|
| `node(n, kind)` | a node and its kind |
| `label(n, text)` | what the UI calls it |
| `key(n, text)` | the source's own key (a path, for a folder) |
| `edge(from, to, kind)` | |
| `prop(n, name, text)` | a property that is text, a boolean or a time |
| `num(n, name, int)` | a property that is an integer |

```
query reached
    to(a, b) = edge(a, b, :Links)
    to(a, c) = to(a, b) && edge(b, c, :Links)
    select b where key(h, "Home.md") && to(h, b)
end
```

A kind is the source's name for it, as in `Query::All`: the folder index calls its symbols `:Definition`. `startswith` on `label` or `key` reads only what starts so. Floats, vectors, bytes, references and nulls are not offered.

The result is a table, whose node cells are references, and the nodes the rows name with the source's edges among them. Derived relations are not drawn.

## Who calls it
`query(source, q)` is what every place that lets someone write a query calls instead of `Source::query`: the query box, the graph panel ("Show in Graph"), the agent's `source.text_query` (in the app and over MCP) and the server's query endpoint. It answers a `datalog` text itself and passes everything else to the source. A source that lives elsewhere says so (`Source::forwards_queries`, the web client's `RemoteSource`), so the text goes there and is run beside the data: no client reads a whole graph over the network. No source declares the dialect in its capabilities; `offered(descriptor)` says who has it: every source but a folder, whose graph is its index's.

The run is on a thread of its own on native targets, and dropping the future cancels it. In a browser it is on the page's thread, with the page's clock and a deadline of 1 s (a source that lives in the page: a parsed trace, git history).

## Two Datalogs on a Sophia source
A Sophia source already answers `query`: the same syntax over the **store's** relations (`store-base-v0`: `def`, `refs`, `name`, …). `datalog` asks the source's **graph** (`graph@1`). Both stay (decided 2026-12-28, WP-20): they see different things, and a saved query carries its dialect. So that a person knows which they are writing:

- the query box shows the relations of the chosen dialect under the text;
- a `datalog` mistake ends with the relations of `graph@1`, and an unknown relation in either dialect is named beside the relations that dialect has.

## Bounds
`limits()`: 10,000 rows, 100 million join steps, 1 million derived tuples, 256 MiB estimated, 10 s (1 s in a browser), cancellable; the query text at most 64 KiB; at most 100,000 nodes. Over a part of a graph (the source truncated it, or it has more nodes) a query with `!` or `count` is refused and any other answer is marked truncated.

- The estimate of bytes does not count the facts themselves, which hold a copy of the graph's labels, keys and properties.
- A relation's facts are made when a query first reads it, and nothing is kept between queries: a source gives no version of its graph to check a cache against. Measured on 2026-12-28 on this repository's own index in a release build (cut at 100,000 nodes, 208,000 edges; a temporary test around `IndexSource::build`, `Query::All` and `answer`): `All` 1.3 s, a query over `node` that finds nothing 35 ms, listing every node (10,000 rows) 90 ms, the closure over links 1.7 s. Making all the facts up front had cost 1.8 s for each of them.
- That index is over the node cap, so on a repository of this size `!` and `count` are refused.
- A source answers `All` with what it has. A folder source does not answer it (its index does), and a database gives its schema graph, not its rows.
- An edge to a node the source did not list is not a fact.

## Secrets
Facts hold what a source shows of a node. A secret is never a property, and how a source was reached is not in its graph (`tests/secrets.rs`). No source here takes a password; a database is opened from a path.
