#implementation

> Several changes in one write transaction: new records, nominal entities, names added, moved, renamed and removed, and memberships. Source: `batch.rs`.
>
> Sources: [[SPEC-010 Store-Truth Folders and Generated Files]] §8; [[SP-008 Edits span several transactions]]. code: `batch.rs`

`Store::apply_batch(at, batch)` writes the whole batch or nothing. `at` is the log position the caller planned from: it reads `last_seq`, plans with ordinary reads, and the write refuses with `LogMoved` if anything was logged meanwhile. The caller then plans again. So the planning reads need no transaction of their own, and everything a plan depends on (names, memberships, laid-out names) is as planned when it is written, because every change to them is logged.

The cost of this choice: an unrelated write also makes a caller plan again. A store that is written without pause can starve an edit; [[edit]] gives up after 8 tries.

Each step is the same code as the single call (`update`, `rename`, `remove`, `add`, `new_nominal`, `add_method`, `remove_method`), through the `_in` helpers of [[logic]].

All writes go through one `WriteTx`, so B-010's test (a backend that fails its n-th write leaves the store unchanged) can wrap the transaction. It is not written yet.

**Comments** (B-041): `Batch::comments` sets are recorded last, after the names have moved ([[comment_sets]]).

`built_ins` are the language's own entities that a membership needs (a method of `+` in a store that has no `+` yet); one that exists is left as it is.
