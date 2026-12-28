---
title: "graph-query — implementation notes"
tags: [crate-notes, datalog]
---
Notes for `moonkale-graph-query` (WP-20). Design: [[ADR-0038 One Datalog engine for Sophia and the graph]]. Nothing in the app calls it yet: the `datalog` dialect in the workspace is the next step.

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

## Bounds
`limits()`: 10,000 rows, 100 million join steps, 1 million derived tuples, 256 MiB estimated, 10 s, cancellable; the query text at most 64 KiB; at most 100,000 nodes. Over a part of a graph (the source truncated it, or it has more nodes) a query with `!` or `count` is refused and any other answer is marked truncated.

- The deadline is not enforced on wasm (the engine has no clock there); the browser needs one before it runs queries.
- The estimate of bytes does not count the facts themselves, which hold a copy of the graph's labels, keys and properties.
- A source answers `All` with what it has. A folder source does not answer it (its index does), and a database gives its schema graph, not its rows.
- An edge to a node the source did not list is not a fact.

## Secrets
Facts hold what a source shows of a node. A secret is never a property, and how a source was reached is not in its graph (`tests/secrets.rs`). No source here takes a password; a database is opened from a path.
