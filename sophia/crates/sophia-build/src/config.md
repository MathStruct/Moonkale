#implementation

> `sophialang.toml`: which language a tree of source files is written in. Source: `config.rs`.
>
> Sources: [[SPEC-012 Sophialang Source Files]] §3. code: `config.rs`, [[resolve]] (the built-ins and operators)

The file declares; the program implements. `Config::parse` refuses every difference and names the entry: an unknown key, another normaliser, a missing or unknown built-in type, function or operator, an operator in another precedence group.

- **`identity`** is what can change ids, **`syntax`** what cannot.
- **`prims`:** each name must be in the table of operations ([[prims]]) with exactly its type, an integer being all `Int64` or all `UInt64`, or be one that the table lists as without a meaning (`load_int64`, `launch`; their declared type is taken as written). Each type must read as one type over the built-ins. [[sophia_build]] refuses a definition that uses a primitive not listed. One name has one type in a tree.
- **`checks`** changes no id and may be absent: `types = "simple"` asks for [[sophialang_check]]. Any other name is refused. `prim_types()` gives it the primitives' types.
- **`stage = "frozen"`** is refused until B-122.
- **`Config::current()`** is the configuration this program implements, without primitives. A test compares it with a written one, so a new built-in cannot be forgotten there.
