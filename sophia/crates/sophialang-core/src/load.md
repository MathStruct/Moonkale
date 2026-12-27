#implementation

> Definitions by id, for the interpreter ([[sophialang_eval]]) and the checks ([[well_formed]]). Source: `load.rs`.
>
> Sources: original to this repository. code: [[definition]].

`Definitions` is the one method both need: a definition together with the ids of its recursive group, since its terms name the group's members by number. `declaration` finds what declares a nominal entity: a struct's layout, a relation's signature. `Records` answers it from memory; `load_record` helps an implementation over a store. A group with a missing member, or a record that does not decode, is `None`.
