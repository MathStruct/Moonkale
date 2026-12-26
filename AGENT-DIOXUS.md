# Moonkale UI reference

## Dioxus 0.7 in brief

This repo uses Dioxus **0.7**; older APIs (`cx`, `Scope`, `use_state`) are gone.
- Components are `#[component] fn Name(props…) -> Element`. Props are owned (`String`, `Vec<T>`), `Clone + PartialEq`. Wrap heavy props in a pointer-compared newtype rather than cloning them each render.
- State: `use_signal`, `use_memo`, `use_resource`, plus context (`use_context_provider` / `use_context`). Read with `.read()` or `sig()`, write with `.write()`, `.set()` or `.with_mut()`; read without subscribing with `.peek()`.
- Don't hold a signal guard across an `.await`; `clippy.toml` bans it. Don't read and write the same signal in one expression (take the value first).
- `rsx!` takes loops and `if` directly; iterators go in braces. Use `key:` on list items.
- Element events used here: `onmounted` (gives `MountedData`: `get_client_rect`, `scroll`, `set_focus`), `onresize`, `onscroll` (`scroll_top`, `client_height`, …), keyboard and pointer events.
- `document::eval` is the escape hatch to JS. Avoid it for editor state ([JS Interop Boundary](markdown/architecture/JS%20Interop%20Boundary.md)).
- Reference: https://dioxuslabs.com/learn/0.7
