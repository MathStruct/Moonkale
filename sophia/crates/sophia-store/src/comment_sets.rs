//! The comments of a definition, kept as annotations (B-041, SP-001). See
//! `comment_sets.md`.

use std::collections::{BTreeMap, HashSet};

use sophia_hash::Digest;
use sophia_hash::canonical::{Reader, Writer};

use crate::source_build::SOURCES_KEY;
use crate::{Annotation, Backend, ReadTx, Store, StoreError, WriteTx};

type Result<T> = std::result::Result<T, StoreError>;

/// The kind of the annotations that hold comments.
pub const COMMENTS: &str = "comments";
/// The most places one definition may have comments at.
pub const MAX_PLACES: usize = 512;
/// The most bytes of places and lines in one set.
pub const MAX_BYTES: usize = 64 * 1024;

/// Comment lines by place. The places are the language's (sophialang's
/// anchors); the lines are data.
pub type Comments = Vec<(String, Vec<String>)>;

/// The comments of the definition `target` under the name `name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentSet {
    pub name: String,
    pub target: Digest,
    /// Empty: it has none.
    pub comments: Comments,
}

impl CommentSet {
    fn too_large(&self) -> bool {
        let bytes: usize = self
            .comments
            .iter()
            .map(|(a, lines)| a.len() + lines.iter().map(|l| l.len() + 1).sum::<usize>())
            .sum();
        self.comments.len() > MAX_PLACES || bytes > MAX_BYTES
    }

    /// The set as the `n`-th one written for its name.
    fn annotation(&self, n: u64) -> Annotation {
        let mut w = Writer::new();
        w.str("name", &self.name);
        w.str("n", &n.to_string());
        for (place, lines) in &self.comments {
            w.str("at", place);
            for l in lines {
                w.str("line", l);
            }
        }
        Annotation::new(COMMENTS, vec![self.target], w.finish(), None)
    }

    /// The name, number and set an annotation holds, if it is a well-formed
    /// one within the bounds. Stores are copied between machines, so
    /// anything else is left alone.
    fn decode(a: &Annotation) -> Option<(u64, CommentSet)> {
        let target = *a.subjects.first()?;
        if a.kind != COMMENTS || a.payload.len() > 2 * MAX_BYTES {
            return None;
        }
        let mut r = Reader::new(&a.payload);
        let name = r.expect_str("name").ok()?.to_string();
        let n = r.expect_str("n").ok()?.parse().ok()?;
        let mut comments = Comments::new();
        while !r.is_empty() {
            let (tag, bytes) = r.next().ok()?;
            let text = std::str::from_utf8(bytes).ok()?.to_string();
            match tag {
                "at" => comments.push((text, Vec::new())),
                "line" => comments.last_mut()?.1.push(text),
                _ => return None,
            }
        }
        let set = CommentSet {
            name,
            target,
            comments,
        };
        (!set.too_large()).then_some((n, set))
    }
}

/// The places of a namespace's comments.
const HEAD: &str = "head";
const TAIL: &str = "tail";

/// The comments that are a namespace's and no definition's: those above its
/// definitions and those after them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamespaceComments {
    pub head: Vec<String>,
    pub tail: Vec<String>,
}

impl CommentSet {
    /// The set that holds `comments` for `namespace`. Its subject is derived
    /// from the path: no content, and no part of any content id.
    pub fn of_namespace(namespace: &str, comments: NamespaceComments) -> CommentSet {
        let mut w = Writer::new();
        w.str("sophia", "namespace-comments-v1");
        w.str("path", namespace);
        let places = [(HEAD, comments.head), (TAIL, comments.tail)];
        CommentSet {
            name: namespace.to_string(),
            target: Digest::of(&w.finish()),
            comments: places
                .into_iter()
                .filter(|(_, lines)| !lines.is_empty())
                .map(|(place, lines)| (place.to_string(), lines))
                .collect(),
        }
    }
}

/// The comments of `namespace` and the annotation they come from.
pub fn namespace_comments_in<T: ReadTx + ?Sized>(
    tx: &T,
    namespace: &str,
) -> Result<(NamespaceComments, Option<Digest>)> {
    let subject = CommentSet::of_namespace(namespace, NamespaceComments::default()).target;
    let (comments, id) = comments_in(tx, namespace, &subject)?;
    let mut out = NamespaceComments::default();
    for (place, lines) in comments {
        match place.as_str() {
            HEAD => out.head = lines,
            TAIL => out.tail = lines,
            _ => {}
        }
    }
    Ok((out, id))
}

/// Every set about `target`: (number, set, annotation id).
fn sets_about<T: ReadTx + ?Sized>(
    tx: &T,
    target: &Digest,
) -> Result<Vec<(u64, CommentSet, Digest)>> {
    Ok(tx
        .annotations_of(target)?
        .iter()
        .filter_map(|a| {
            let (n, set) = CommentSet::decode(a)?;
            (set.target == *target).then_some((n, set, a.id))
        })
        .collect())
}

/// The newest of `sets`, by number and then name.
fn newest(sets: impl Iterator<Item = (u64, CommentSet, Digest)>) -> Option<(CommentSet, Digest)> {
    sets.max_by(|a, b| (a.0, &a.1.name, a.2).cmp(&(b.0, &b.1.name, b.2)))
        .map(|(_, set, id)| (set, id))
}

/// The comments `name` has on `target`, and the id of the annotation they
/// come from: the newest set written for the name; without one, the newest
/// of the same content under another name (a rename keeps them); without
/// one either, those of the content `target` supersedes, all above the
/// definition (`""` as the place), so that an edit made without text loses
/// none. A store built from source files holds exactly what its files say,
/// so only the first applies there.
pub fn comments_in<T: ReadTx + ?Sized>(
    tx: &T,
    name: &str,
    target: &Digest,
) -> Result<(Comments, Option<Digest>)> {
    let sets = sets_about(tx, target)?;
    let own = newest(sets.iter().filter(|s| s.1.name == name).cloned());
    if let Some((set, id)) = own {
        return Ok((set.comments, Some(id)));
    }
    if tx.meta(SOURCES_KEY)?.is_some() {
        return Ok((Comments::new(), None));
    }
    if let Some((set, id)) = newest(sets.into_iter()) {
        return Ok((set.comments, Some(id)));
    }
    let mut before = None;
    for lineage in tx.lineages_of(target)? {
        for e in tx.lineage(&lineage)? {
            if e.id == *target && e.supersedes.is_some_and(|d| d != *target) {
                before = e.supersedes;
            }
        }
    }
    let Some(before) = before else {
        return Ok((Comments::new(), None));
    };
    let sets = sets_about(tx, &before)?;
    let own = newest(sets.iter().filter(|s| s.1.name == name).cloned());
    let Some((set, id)) = own.or_else(|| newest(sets.into_iter())) else {
        return Ok((Comments::new(), None));
    };
    let lines: Vec<String> = set.comments.into_iter().flat_map(|c| c.1).collect();
    if lines.is_empty() {
        return Ok((Comments::new(), None));
    }
    Ok((vec![(String::new(), lines)], Some(id)))
}

impl<B: Backend> Store<B> {
    /// The comments `name` has on `target` ([`comments_in`]).
    pub fn comments(&self, name: &str, target: &Digest) -> Result<Comments> {
        self.read(|tx| Ok(comments_in(tx, name, target)?.0))
    }

    /// The comments of `namespace` ([`namespace_comments_in`]).
    pub fn namespace_comments(&self, namespace: &str) -> Result<NamespaceComments> {
        self.read(|tx| Ok(namespace_comments_in(tx, namespace)?.0))
    }

    /// Records `set`, unless the store already reads it that way.
    pub(crate) fn set_comments_in(&self, tx: &mut dyn WriteTx, set: &CommentSet) -> Result<()> {
        if comments_in(tx, &set.name, &set.target)?.0 == set.comments {
            return Ok(());
        }
        if set.too_large() {
            return Err(StoreError::CommentsTooLarge(set.name.clone()));
        }
        let n = sets_about(tx, &set.target)?
            .iter()
            .map(|s| s.0)
            .max()
            .unwrap_or(0);
        self.annotate_in(tx, &[set.annotation(n + 1)])?;
        Ok(())
    }

    /// Leaves a built store with exactly the sets of `wanted`, each the
    /// first of its name, so that building the same files again writes
    /// nothing.
    pub(crate) fn replace_comments(
        &self,
        tx: &mut dyn WriteTx,
        wanted: &[CommentSet],
    ) -> Result<()> {
        let mut sets = BTreeMap::new();
        for set in wanted.iter().filter(|s| !s.comments.is_empty()) {
            if set.too_large() {
                return Err(StoreError::CommentsTooLarge(set.name.clone()));
            }
            let a = set.annotation(1);
            sets.insert(a.id, a);
        }
        let keep: HashSet<Digest> = sets.keys().copied().collect();
        for subject in tx.annotation_subjects()? {
            for a in tx.annotations_of(&subject)? {
                if a.kind == COMMENTS && !keep.contains(&a.id) {
                    tx.remove_annotation(&a.id)?;
                }
            }
        }
        self.annotate_in(tx, &sets.into_values().collect::<Vec<_>>())?;
        Ok(())
    }
}
