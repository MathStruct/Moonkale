#implementation

> The query IR over the store's base relations: `Base`, and `sophia-datalog`'s IR with it put in. Source: `base.rs`, the module `ir`.
>
> Sources: [[SPEC-007 Sophia Query Language]] §2–§3. code: `base.rs`

- `Base` lists the eight base relations (`def`, `refs`, `name`, `member`, `nominal`, `uses`, `annotation`, `fact`) with their column sorts. `Base::SCHEMA` (`store-base-v0`) is hashed into every query id.
- `Base` implements `sophia_datalog::Schema`: besides names and sorts, the access columns (what `ReadTx` offers on every backend), the two wide lookups, and `name`'s prefix column.
- `Pred`, `Atom`, `Literal`, `Rule`, `Select` and `Query` are the generic IR over `Base`. A `Query` is parameters (sorts), local predicates (arities), rules, and one select whose outputs are variables or `count(v)`.
- Variables are numbered per rule; names live in `Names`, never in the IR, exactly as sophialang keeps names out of hashed terms.
