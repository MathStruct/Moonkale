//! Comments between a text and the store (B-041). See `text_comments.md`.

use std::collections::HashMap;

use sophia_hash::Digest;
use sophia_store::{Comments, ReadTx, StoreError, Target, comments_in};
use sophialang_syntax::Limits;
use sophialang_syntax::comments::{Anchor, Comment, ItemComments, extract, insert};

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

/// The record a name's comments are kept on: its definition, or a
/// relation's signature.
pub(crate) fn kept_on<T: ReadTx + ?Sized>(
    tx: &T,
    target: Target,
) -> Result<Option<Digest>, StoreError> {
    let id = match target {
        Target::Content(d) => return Ok(Some(d)),
        Target::Nominal(id) => id,
    };
    for e in tx.relation(&id)? {
        if tx.kind_of(&e.member)?.as_deref() == Some("relation") {
            return Ok(Some(e.member));
        }
    }
    Ok(None)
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
