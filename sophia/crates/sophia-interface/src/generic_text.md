#design

> The methods a text gives generic functions, and what saving them changes in their relations (B-123). Source: `generic_text.rs`.

> Sources: [[Generic Functions and Structs]] §3, §4. code: `generic_text.rs`, [[edit]], [[propose]]

A method is a content record of kind `method` without a name; a generic function is a nominal entity of kind `generic` whose relation holds its methods. `memberships` compares what a text gives with what the store holds, for a save ([[edit]]) and a proposal ([[propose]]) alike.

- A generic function the text **declares** (`generic area`) ends up with exactly the text's methods. The text of its name, and a namespace file, do this.
- One the text only **adds to** keeps its other methods; a method leaves only when the text has one with the same parameter types.
- Two methods with the same parameter types in one text are refused. A set that `sophia build` would refuse is refused too, by the same function (`table_faults`): some call would fit two methods with neither more specific ([[Generic Functions and Structs]] §5.4; the method that settles it is added with them, or first), or a parameter names what a run cannot see (SP-016).

**Text.** The text of a generic function's name is `generic NAME` and its methods, in an order that depends on their text alone ([[read_back]], `print_generic_checked`). Comments above the declaration are kept on the entity, a method's on its record under the generic function's name. The name's text token covers them. A `generic` with no methods is a text too; the other entities without a member (`abstract`, and the like) still have none.

**Methods of built-ins** (B-123, [[Generic Functions and Structs]] "step d"). A built-in has no name, so its method is in the text of its home type (`home_type`, [[builtin_methods]]): `print_target` appends it, `text_snapshot_in` counts it in the token, and `memberships` lets a text that speaks for the type (`owned_types`) remove it. A text speaks for a type under the type's smallest name alone.

