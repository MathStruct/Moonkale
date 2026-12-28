#implementation

> Which methods a built-in operator or function may have, and which type of the tree such a method belongs with (B-123). Source: `builtin_methods.rs`.
>
> Sources: [[Generic Functions and Structs]] §5.6. code: [[sophia/crates/sophialang-core/src/methods|methods]], [[sophia_build]], [[generic_text]]

- `OPERATORS` and `FUNCTIONS` may have methods. `==` and `!=` may not yet ([[Generic Functions and Structs]] §5.6).
- `home_type`: the first parameter whose outermost type, after shorthands, is a `data`, a struct or an abstract type of the program. A built-in has no declaration and no name of its own, so a text and an export print the method with this type.
- `refusal`: a method without such a parameter could only be about built-in types, whose meaning is the operator's own. An operator takes two arguments.
- A `getindex` method that the built-in meaning would always win over is refused too ([[Array Values]]): a type as its first parameter, a `Vector` and an `Index`, or a `Matrix` and two (an integer in the place of an `Index` too, since the built-in one refuses it).
- A signature with bounds (`Ty::Where`) is looked into; a type parameter counts as the type of its bound.
- Abstract types have no text yet (B-115). When they do, `owned_types` and `print_target` ([[generic_text]]) must count them, or a method whose home type is one would be in no text.
