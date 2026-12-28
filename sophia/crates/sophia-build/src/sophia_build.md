#implementation

> `sophia build`: a store from a folder of `.sph` files. Source: `sophia_build.rs`.
>
> Sources: [[SPEC-012 Sophialang Source Files]] §4 and §5; [[S-ADR-0013 sophialang source lives in files until the store takes over]]. code: `sophia_build.rs`, [[config]], [[tree]], [[named]], [[source_build]]

1. **`Tree::read(folder)`** reads `sophialang.toml` and every `.sph` file. Bounds: 512 KiB a file, 20 000 files, 256 MiB in all. A link out of the folder is refused; a link inside is skipped, since its target is read where it is. Names that start with a dot are skipped.
2. **`Tree::plan()`** checks the configuration, elaborates all files as one text and hashes them, without a store. It lists every fault it finds, with file, line and column.
3. **`Plan::write(store)`** compares with the last build and replaces it in one transaction.

**Ids.** Content ids are computed as everywhere. The id of a relation or a struct comes from its full name (`named_nominal`), so every clone agrees. A relation's members are its signature and the rules with it as head; a struct's is its layout, so new fields change no other id. A generic function's are its methods, from whichever files write them; a method has no name, and two with the same parameter types are refused, naming both places (B-123).

**Captured names.** A new definition in an inner namespace can take over a name that an older definition meant. The files' diff shows nothing at the older one. For each path a definition uses, the build compares what it means among the last build's names with what it means now. If they differ, and the stored definition did refer to the old meaning, the build reports it. The other direction counts too: an inner definition goes, and the outer one is meant again. Operators written infix always mean the built-ins, so they cannot be captured.

**The mandatory checks** ([[well_formed]], B-129) run at the end of `Tree::plan`, on the hashed definitions. A tree with an ill-formed definition is refused, each fault at the definition's name; terms keep no positions. `check_store` (`check.rs`) runs the same checks over a store and only reports.

**The type checker** ([[sophialang_check]], B-130) runs after them, where `sophialang.toml` asks for it. A wrong type refuses the tree in the same way; what is not decided is listed in `Plan::undecided`, and `sophia build` prints it.

**`Plan::run_tests`** and **`test_store`** run `test` definitions ([[test_results]]).

**Methods that no call could choose** are refused (B-131): one whose parameters name what a run cannot see ([[sophia/crates/sophialang-core/src/methods|methods]]), and two of which some calls fit both and neither is more specific, unless a third takes exactly those calls. The second rule holds for a save through the interface too (`table_faults`). A call with a number of arguments no method takes is listed like a hole, not refused (`Plan::unmatched`).

**Not here:** a captured path inside a method (it shows as a changed member, not by name), freezing (B-122), writing files back (B-041).

Tests: `tests/build.rs`, `tests/methods.rs`. Same ids on all four backends; a rebuild holds what a fresh build holds; recursion across files gives the ids of one text; 200 random trees spread over files in random ways give the same records.

**The language's own source** is `sophia/lang/`. `tests/lang.rs` builds it in CI, compares the sample's ids with `sophialang_core::samples`, runs its tests, and reads every text back. To look at it: `sophia build sophia/lang`, then `sophia text std.list.append`.

**File comments** (B-132): what a file holds above `namespace` and after its last definition is kept for the namespace ([[comment_sets]]), one block per file, distinct blocks only, sorted by their lines.

**Where a fault is** (B-130b): the range of the fault's place ([[places]]), of the nearest place above it that is written, or the name's.

**Methods of built-ins** (B-123). A method of `+`, `length` and the like joins the built-in's relation (`SourceBuild::built_in_members`). Which it may be is checked once the types are hashed ([[builtin_methods]]); a call of `length`, `map`, `size` or `reshape` that no method takes is listed with the unmatched calls. Not `length` with one argument, `size` with two, `reshape` with three, and not `getindex`: vectors and matrices take those without a method ([[Array Values]]).
