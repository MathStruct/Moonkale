//! Comments between a text and the store (B-041). See `text_comments.md`.

use std::collections::HashMap;

use sophia_hash::Digest;
use sophia_store::{Comments, NamespaceComments, ReadTx, StoreError, Target, comments_in};
use sophialang_syntax::Limits;
use sophialang_syntax::comments::{
    Anchor, Comment, HEAD_END, ItemComments, block, extract, insert,
};

use crate::ExportedFile;

/// The comments of a text that has been parsed, by item name.
pub(crate) fn of_text(text: &str) -> HashMap<String, Comments> {
    let found = extract(text, Limits::default()).unwrap_or_default();
    found
        .items
        .into_iter()
        .map(|i| {
            let comments = i
                .comments
                .into_iter()
                .map(|c| (c.anchor.to_string(), c.lines))
                .collect();
            (i.item, comments)
        })
        .collect()
}

/// The comments of a text that are no item's: the namespace's.
pub(crate) fn of_namespace(text: &str) -> NamespaceComments {
    let found = extract(text, Limits::default()).unwrap_or_default();
    NamespaceComments {
        head: found.head,
        tail: found.trailing,
    }
}

/// Puts the namespace's comments around an exported file: the head above
/// everything, closed by [`HEAD_END`], the tail after the last definition.
pub(crate) fn around(file: &mut ExportedFile, comments: &NamespaceComments) {
    if !comments.head.is_empty() {
        let mut head = format!("{}{HEAD_END}\n", block(&comments.head));
        if !file.text.is_empty() {
            head.push('\n');
        }
        for span in &mut file.spans {
            span.1 += head.len() as u32;
            span.2 += head.len() as u32;
        }
        file.text.insert_str(0, &head);
    }
    if !comments.tail.is_empty() {
        if !file.text.is_empty() {
            file.text.push('\n');
        }
        file.text.push_str(&block(&comments.tail));
    }
}

/// The member of a nominal entity that its text is printed from: a
/// relation's signature, a struct's layout, an abstract type's record. `None`:
/// it has no text.
pub(crate) fn member_of<T: ReadTx + ?Sized>(
    tx: &T,
    id: &Digest,
) -> Result<Option<Digest>, StoreError> {
    let Some(n) = tx.nominal(id)? else {
        return Ok(None);
    };
    // A generic function's declaration has no record: its comments are
    // about the entity.
    if n.kind == "generic" {
        return Ok(Some(*id));
    }
    let kind = match n.kind.as_str() {
        "relation" => "relation",
        "struct" => "layout",
        "abstract" => "abstract",
        _ => return Ok(None),
    };
    for e in tx.relation(id)? {
        if tx.kind_of(&e.member)?.as_deref() == Some(kind) {
            return Ok(Some(e.member));
        }
    }
    Ok(None)
}

/// The record a name's comments are kept on: its definition, or the member
/// its nominal entity is printed from.
pub(crate) fn kept_on<T: ReadTx + ?Sized>(
    tx: &T,
    target: Target,
) -> Result<Option<Digest>, StoreError> {
    match target {
        Target::Content(d) => Ok(Some(d)),
        Target::Nominal(id) => member_of(tx, &id),
    }
}

/// `text`, a printed text, with the comments of what it defines: `defined`
/// is (name in the text, full name, record).
pub(crate) fn placed<T: ReadTx + ?Sized>(
    tx: &T,
    text: String,
    defined: &[(&str, &str, Digest)],
) -> Result<String, StoreError> {
    let mut sets = Vec::new();
    for (item, full, id) in defined {
        let (comments, _) = comments_in(tx, full, id)?;
        if comments.is_empty() {
            continue;
        }
        sets.push(ItemComments {
            item: item.to_string(),
            comments: comments
                .into_iter()
                .map(|(place, lines)| Comment {
                    anchor: place.parse().unwrap_or_else(|()| Anchor::definition()),
                    lines,
                })
                .collect(),
        });
    }
    Ok(if sets.is_empty() {
        text
    } else {
        insert(&text, &sets)
    })
}
