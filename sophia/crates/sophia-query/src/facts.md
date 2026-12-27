#implementation

> The store as the engine's facts: `StoreFacts` implements `sophia-datalog`'s `Relations` over one `ReadTx`. Source: `facts.rs`.
>
> Sources: [[SPEC-007 Sophia Query Language]] §2, §6. code: `facts.rs`

- A probe reads through the access paths `kind_of`, `records_of_kind`, `refs_of`, `dependants`, `name`, `names_of`, `relation`, `memberships_of`, `nominal`, `record`, `annotation`, `annotations_of`, `facts_of`; the columns that have one are named by `Base`'s `Schema` implementation ([[base]]).
- A full scan reads `all_kinds`, `all_refs` and so on. A full scan of `annotation` or `fact` enumerates the subjects those tables hold (`annotation_subjects`, `fact_subjects`), not definitions and entities: a subject may be any digest (G-BUG-19).
- The prefix read of `name` pages `names_from` from the prefix, under its namespace part (up to the last `.`), and stops at the first path past the range.
