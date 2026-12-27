#implementation

> `test` definitions: running them, and keeping their results as facts in a store. Source: `test_results.rs`.
>
> Sources: SR-54; [[SPEC-001 Sophia Store v0]] §8, [[SPEC-002 Sophialang Principles]] §8; [[Backlog Sophialang]] B-128. code: [[sophialang_eval]].

`Plan::run_tests` runs the tests of a folder, without a store, every time. `test_store` runs those of a store and keeps each result as a fact; next time it runs only the tests without one.

**The fact:** kind `test-result`, about the test's id, by `sophialang-eval`. Its `by_version` holds the interpreter's version **and the limits**, since a result holds for these only. Its value is `passed`, `false` with both sides, or `broken` with the reason and the definition that was running.

**Why an unchanged id is enough.** The id covers everything the test reaches, so a test runs again exactly when something it reaches changed. Names, comments and unrelated definitions change nothing. This holds only for a test that uses no struct, whose layout can change under the same id, and `sophia test` has no methods yet. In slice b of B-131 a result records the relations it read.

**Not kept:** a result that the id does not settle, that is a missing definition, or something the interpreter cannot do yet (`EvalError::is_settled`), and that of a test that uses a struct. These tests run every time.

**`sophialang_eval::VERSION`** must be raised when a program may give another result or take other steps. A test pins the version together with the steps of one program, as a reminder; it cannot see every such change.

**Facts stay** when a build removes the test's definition. So going back to an older text finds its results again, and the store grows by one small fact for each version of a test that ran. Deleting the store clears them.

A kept failure shows the constructor names of the time it ran, since names are not part of an id.

Tests: `tests/build.rs` (`results_are_kept_until_the_test_changes`), `sophia-cli/tests/build.rs`.
