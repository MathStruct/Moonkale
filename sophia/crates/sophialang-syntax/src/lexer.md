#implementation

> Tokens for every profile, and the parse limits. Source: `lexer.rs`.
>
> code: `lexer.rs`

Tokens are:
- identifiers, and backquoted names: operators (`` `+` ``), or a keyword used as a name (`` `let` ``);
- literals: `0x…` is an unsigned 64-bit integer; floats use Rust's shortest round-trip form; strings and characters take escapes;
- `#hex` (a content id) and `##hex` (a nominal id);
- `@markers`;
- symbols, including both `-->` and `→`;
- newlines, which only blocks treat as significant.

`#` starts a comment, and so do `##`, `###` and `//`, unless `#` or `##` is followed by exactly 64 hex digits (2026-12-26, B-101; `##` was an error). So an id with a digit missing reads as a comment.

An integer token is an unsigned magnitude, and the parser applies the sign, so `i64::MIN` reads back. A backquoted name is not empty and has no whitespace, as in the store's paths. `'''` is an error.

`Limits` default to 512 KiB, 2²⁰ expression nodes and 4096 definitions per text (SR-50). They bound size, never nesting (2026-10-24, SP-015 / SR-145): the depth limit of 128 is gone; depth costs memory (explicit stacks), never a refusal or a crash.

`Tok` implements `Display` for diagnostics: a token as written, in backquotes (`` `)` ``, `` `@prim` ``, `` `##023be898216c…` `` shortened), a string or character literal quoted, and "end of line" or "end of text".

`lex_with_comments` also returns the spans of the skipped comments, for [[comments]].
