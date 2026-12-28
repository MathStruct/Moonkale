#implementation

> `test` definitions: running them in a world, and keeping their results as facts in a store. Source: `test_results.rs`.
>
> Sources: SR-54, SR-76, SR-85; [[SPEC-001 Sophia Store v0]] §8, [[SPEC-002 Sophialang Principles]] §8, [[SPEC-006 Worlds, Artifacts and Evidence]] §2; [[SP-006 Open method tables versus content addressing]]; [[Backlog Sophialang]] B-128, B-131. code: [[sophialang_eval]], [[dispatch]].

`Plan::run_tests` runs the tests of a folder, without a store, every time. `test_store` runs those of a store and keeps each result as a fact; next time it runs only the tests whose result no longer holds.

**The world.** `test_store` takes one snapshot at the start, and every test runs with the methods and struct layouts of that world. `TestRun::world` names it.

**The fact:** kind `test-result`, about the test's id, by `sophialang-eval`. Its `by_version` holds the interpreter's version, what a result records (`reads=1`) **and the limits**, since a result holds for these only. Its value is `passed`, `false` with both sides, or `broken` with the reason and the definition that was running; after it, the `dispatch` facts it rests on, each with its caller. Its inputs are the test, and each relation the run read, at its version: the generic functions it called, the structs it used, and the functions the world did not have, at version 0.

**When it holds.**
1. No relation it read has moved. This is the store's `is_stale`, the rule for every fact.
2. Or only generic functions have, and none of the calls behind the result is stale by their own rule ([[dispatch]]): a method it reached is gone, or a new one could be chosen. So a new method that its calls cannot reach leaves a result as it is. The relation's version alone, which is what other readers of the fact see, says "stale" too often and never too seldom.
3. A struct or an abstract type whose relation has moved always makes a result stale: another layout, or another parent (B-115).

Names, comments and unrelated definitions change nothing: what a test reaches by content is in its id.

**Not kept:** a result that all this does not settle (`EvalError::is_settled`). That is a missing definition, something the interpreter cannot do yet, and a call without a method, with an ambiguity, or of a function that the world does not have. These tests run every time. So does one whose relations another writer changed during the run.

**An earlier world** (`sophia test --world ID`): every test runs, and nothing is read from or written to the kept results. The tests are those the store names now, since a world holds no names. In a store that is the truth this always works. A store built from files drops what no file has any more (SR-146); a call that needs a dropped method says so, and building the older files gives the same world again.

**`sophialang_eval::VERSION`** must be raised when a program may give another result or take other steps. A test pins the version together with the steps of one program, as a reminder; it cannot see every such change.

**Facts stay** when a build removes the test's definition. So going back to an older text finds its results again, and the store grows by one small fact for each version of a test that ran. Deleting the store clears them.

A kept failure shows the names of constructors and structs at the time it ran, since names are not part of an id.

Tests: `tests/methods.rs` (the P0 gate's demonstration 3 is `an_earlier_world_reproduces_its_results` and `a_store_that_is_the_truth_runs_an_earlier_world`), `tests/build.rs` (`results_are_kept_until_the_test_changes`), `sophia-cli/tests/build.rs`.
