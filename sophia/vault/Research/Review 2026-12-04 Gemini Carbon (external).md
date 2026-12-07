#reference #open-problem

> The Gemini 4 Carbon review of Sophia at `ec58583` (2026-12-04), kept outside the repository in `~/Code/CategoryTheory/Sophia-Review-Gemini-4-Carbon-2026-12-04/` (four reports: bugs, inefficiencies, documentation, target assessment). It lists 32 untracked findings `G-BUG-01` to `G-BUG-32` with file and line. This note records each finding triaged so far, whether a test reproduced it, and what was done. Triage follows the review's own priority list (report 04), starting with identity and security. The remaining findings are listed at the end as not yet triaged.
>
> Sources: the review's `01-bugs-and-correctness.md` and `04-target-assessment-moonkale-lenticulum-sophialang.md`; the tests named below. code: `sophia-hash/src/component.rs`, `packages/services/content-id/src/component.rs`, `sophia-store/src/duckdb_store.rs`, `sophia-ingest/src/module.rs`, `sophialang-syntax/tests/review_gemini.rs`.

## Verdicts

| finding | claim | verdict | what was done |
|---|---|---|---|
| G-BUG-01 (High) | Collapsing a symmetric recursive group into classes does not reorder the quotient, so the stored quotient orders to other bytes and saving an unchanged group mints new ids | **Correct, and in both implementations.** The review's 4-member counterexample fails with the label after the references (not with the label first). On generated two-sheet covers, 4847 of 40 000 orderings in `sophia-hash` and 1264 in Moonkale's `moonkale-content-id` differed from their own stored quotient | **Fixed (2026-12-07):** the quotient is ordered again as a group of its own until nothing collapses, in both crates. Ids changed for affected groups, so `sophialang-core@0` → `@1` and `NORMALIZER_VERSION` 8 → 9 (goldens re-blessed, Sophia's copy in `sophia-ingest/tests/golden-moonkale` re-copied). Tests: `a_two_class_quotient_orders_like_its_group`, `every_quotient_orders_like_its_group` (sophia-hash), `every_quotient_has_its_groups_identities` (content-id). See [[component]] |
| G-BUG-02 (High) | `binder_uses` keys a `Match` arm's binders by the arm body's address and overwrites the body's own binder-use flag | **Correct** (`g_bug_02_match_arm_preserves_dependent_pi_binder` fails; the same Pi outside a `Match` round-trips) | test kept, ignored until B-097 |
| G-BUG-03 (High) | `i64::MIN` prints as text that does not lex back | **Correct** (`g_bug_03_minimum_int64_round_trips`: "integer literal out of range") | B-097 |
| G-BUG-04 (High) | `{x::T}` with `Usage::Many` parses back as `Usage::Zero` | **Correct** (`g_bug_04_implicit_many_binder_preserves_usage`). The second claim, that `SBody::Sugar` drops a lambda's binder flags, was **not reproduced**: the printer uses explicit syntax for such lambdas (`g_bug_04_function_preserves_lambda_binder_flags` passes) | B-097 |
| G-BUG-05 (Medium-High) | A `Match` motive is dropped on print; duplicate constructor names resolve to the first | **Both correct** (`g_bug_05_match_preserves_motive`, `g_bug_05_match_preserves_constructor_with_duplicate_name`) | B-097 |
| G-BUG-06 (Medium) | (1) `Vec(Int64).nil` does not parse; (2) an unresolved name under a same-named binder is captured; (3) keyword store names print unquoted | (1) **not reproduced**: the printer writes `@con(Vec(Int64), 0)`, which parses. (2) and (3) **correct** (`g_bug_06_unresolved_name_stays_free_under_same_named_binder`, `g_bug_06_keyword_store_reference_round_trips`) | B-097 |
| G-BUG-09 (High) | DuckDB's `only_views`: (1) CTE names collected across the whole tree, checked only against stored tables, so a CTE in one `UNION` branch admits the catalog's `sqlite_master` in another; (2) a trailing `--` comment comments out the wrapper; `;` in a string is refused; (3) the timer is dropped after `RESET memory_limit` | (1) **Correct**: the query printed every table's DDL. (2) **Correct** for the comment; the `;` refusal is a false refusal, not a hole. (3) A race; **not reproduced** by a test | **Fixed (1) and (2a):** a CTE may not shadow any table or view the catalog knows, internal ones included; the wrapper puts a newline after the query. Test `duckdb_cte_names_are_scoped_and_comments_end`. (2b) and (3) left; see [[duckdb_store]] |
| G-BUG-25 (Medium-High) | Julia include discovery: (1) absolute paths and `..` read files outside the package; (2) a file including itself inside a `module` block recurses until the file limit; (3) a file is read whole before the byte limit is checked | (1) **Correct**: `include("/abs/secret.jl")` read the file. (2) correct but bounded (`MAX_MODULE_FILES`). (3) correct by reading; not shown by a test | **Fixed (1):** every file must lie inside the package (the root file's directory, or its parent when that is `src`), on the canonical path. Test `includes_stay_inside_the_package`. (2) and (3) left; see [[module]] |

## Review of the G-BUG-01 fix

Codex (gpt-6.2-sol) reviewed the fix and raised 7 points:

- **Accepted and fixed:**
  - The new quotient step did work not charged to the budget: `sophia-hash` rebuilt a member-sized translation per encoding; `content-id` searched for representatives in O(k·n) and did not charge the alias sweep. Now: one scratch buffer filled only for the representative's references; representatives found in one charged pass.
  - The tests did not check per-member indices; `content-id`'s test counted disjoint copies as one group. Now both check every member's index, and the cover's connectivity is checked directly.
- **Pre-existing, recorded, not changed:**
  - `canonical_order` accepts unframed encoders, which can tie falsely. The production encoder frames each definition.
  - Decoded quotient definitions fed straight back to `normalise_batch` lose their internal edges (`Term::Member` is not a draft edge). No caller does this; the editor path re-elaborates from text.
  - Panics on references out of range and on `n = 0` in the low-level API. `normalise_batch` rejects both before calling it.

GLM-5.3 reviewed the same fix independently, with a probe crate that includes both implementations. It checked:

- every strongly connected group of at most 4 members, with the label first and last;
- random groups of up to 7 members, and random relabelings of them;
- covers of symmetric bases, which collapse in two rounds.

The fix held in every case. GLM reported four defects, all fixed:

- the same uncharged translation work Codex found;
- no committed test exercised a second collapse round, or input-order independence for symmetric groups. Now every third generated group is a cover of a cover, and each group is ordered again under a random relabeling, in both crates;
- `Languages.md` still said v8.

## Not yet triaged

G-BUG-02a, 07, 08, 10 to 12, 13 (annotations missing from `node_in`, High), 14, 15 (`text_token` race in group edits, High), 16 to 24, 26 to 32, and the review's reports 02 and 03. Next by priority: G-BUG-13 and 15 (`sophia-interface`), then G-BUG-18 to 20 (`sophia-query`), 26 and 28 (`sophia-ingest`).
