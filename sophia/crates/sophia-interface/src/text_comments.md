#implementation

> Comments between a text and the store (B-041). Source: `text_comments.rs`.
>
> Sources: [[SP-001 Comments inside a definition body]]. code: `text_comments.rs`, [[comments]], [[edit]], [[propose]], [[sophia_interface]]

- `of_text` takes the comments of a saved text, by item.
- `of_namespace` and `around`: the namespace's own comments, read from a whole namespace's text and written around an export (B-132). Spans move with the head, and the export token covers the set. A name's own text (`fetch_text`, `write_text`) neither shows nor changes them.
- `placed` puts a name's stored comments into a printed text, in whatever profile it was printed.
- `member_of`: the record a nominal entity is printed from, a relation's signature, a struct's layout or an abstract type's record.
- `kept_on`: comments are annotations on a record, so they are on that member for a relation or a struct.
