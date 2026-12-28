#implementation

> A store built from `.sph` files: each build replaces what the last one named. Source: `source_build.rs`.
>
> Sources: [[SPEC-012 Sophialang Source Files]] §4. code: `source_build.rs`, [[sophia_build]] (which reads the files)

`Store::replace_sources(&SourceBuild)` is one write transaction:
1. refuses a store that has names, or a mode, of its own (`NotFromSources`): a build must never delete what someone wrote into a store;
2. marks the store (`store/sources`) and sets `store/mode = derived`, so the interface refuses edits. The files are the truth;
3. registers the built-ins and the relations under the ids given;
4. stores the records, then adds, moves and removes names, with log entries and lineages as for an edit;
5. sets every relation's members to exactly those given;
6. collects records that nothing reaches any more ([[folder]], SR-146).

An unchanged build logs nothing.

**What stays behind:** a relation that is gone keeps its nominal row, without a name or members, as in a folder store. Annotations and facts stay too. SPEC-012 §5 says why nothing recorded about a nominal id may be trusted across builds: a later relation of the same name gets the same id.

It is separate from `replace_files` ([[folder]]): there each file is replaced on its own and the names say which file they came from. Here a definition may depend on any file, so the tree is one unit.

**Comments** (B-041): `SourceBuild::comments` holds the files' sets, and the store holds exactly those afterwards ([[comment_sets]]).

`built_in_members` are the methods the files give built-ins: their relations are replaced like any other, and they have no name.
