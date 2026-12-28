//! Edits through text (SPEC-004 §3, S-ADR-0006): parse, normalise, store,
//! move names. A parse error stores nothing. See `edit.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use sophia_hash::Digest;
use sophia_store::logic::fresh_nonce;
use sophia_store::{Backend, Batch, CommentSet, Comments, LogOp, StoreError, Target, Visibility};
use sophialang_core::{Body, Definition, NominalKind, Term};
use sophialang_syntax::comments::unkept;
use sophialang_syntax::{Diagnostic, Item, Limits};

use crate::generic_text::{self as methods, MethodError};
use crate::{Interface, Key, StoreEnv, last_segment, parent_ns, path_from_moonkale, profiles};
use sophialang_core::builtin_methods::extensible;

#[derive(Debug, thiserror::Error)]
pub enum EditError {
    /// The text did not parse; nothing was stored. Ranges are into the text.
    #[error("the text has errors")]
    Diagnostics(Vec<Diagnostic>),
    /// The name changed since the text was fetched.
    #[error("changed since it was read: expected version {expected}, found {found}")]
    Conflict { expected: u64, found: u64 },
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The outcome of a successful edit.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    /// The edited node's new version (for a name: its seq).
    pub version: u64,
    /// What each name in the text now points at.
    pub targets: Vec<(String, Digest)>,
    /// Warnings, such as unresolved names (stored as unresolved).
    pub warnings: Vec<Diagnostic>,
    /// Definitions that still reference content this edit replaced (SP-002).
    pub stale_dependants: Vec<Digest>,
}

type R<T> = Result<T, EditError>;

/// Text that starts with `query` or `select` is a query (SPEC-007 §8);
/// neither is a sophialang keyword.
fn looks_like_query(text: &str) -> bool {
    sophia_query::query_text(text).is_some()
}

fn parse_query(text: &str) -> R<sophia_query::Prepared> {
    // The parser wants a space after the keyword; the rewrite keeps positions.
    let text = sophia_query::query_text(text).map_or_else(|| text.to_string(), |t| t.1);
    sophia_query::prepare_text(&text).map_err(|e| match e {
        sophia_query::Error::Parse { mut at, message } => {
            at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            let end = text[at..]
                .chars()
                .next()
                .map(|c| at + c.len_utf8())
                .unwrap_or(at);
            EditError::Diagnostics(vec![Diagnostic::error(
                sophialang_syntax::Span::new(at, end),
                message,
            )])
        }
        e => EditError::Diagnostics(vec![Diagnostic::error(Default::default(), e.to_string())]),
    })
}

fn query_error(e: sophia_query::Error) -> EditError {
    match e {
        sophia_query::Error::Store(s) => EditError::Store(s),
        e => EditError::Refused(e.to_string()),
    }
}

pub(crate) fn abs(ns: &str, name: &str) -> String {
    if ns.is_empty() {
        name.to_string()
    } else {
        format!("{ns}.{name}")
    }
}

pub(crate) fn head_relation(def: &Definition) -> Option<Digest> {
    match &def.body {
        Body::Rule {
            head: Term::App(h, _),
            ..
        } => match h.as_ref() {
            Term::Nominal(n) => Some(*n),
            _ => None,
        },
        _ => None,
    }
}

/// Runs `save`, which plans its writes from the log position it reads and
/// applies them as one batch, again while something else is written in
/// between.
pub(crate) fn planned<T>(mut save: impl FnMut() -> R<T>) -> R<T> {
    for _ in 0..7 {
        match save() {
            Err(EditError::Store(StoreError::LogMoved { .. })) => {}
            r => return r,
        }
    }
    save()
}

/// A new nominal entity's id (`Store::new_nominal`'s).
pub(crate) fn new_entity(kind: &str) -> Digest {
    sophia_hash::merkle::nominal_id(sophialang_core::LANG, kind, &fresh_nonce())
}

/// The last segment of the path a method item names its generic function by.
pub(crate) fn method_name(item: &Item) -> Option<&str> {
    item.method_of()?;
    let path = item.name().split('#').next()?;
    path.rsplit('.').next()
}

/// Parsed items normalised as one batch, so that recursive groups re-hash
/// together. Definitions come first (`records[..n_defs]`, item
/// `def_index[k]`), then the nominal entities' members (`sigs`, by item): a
/// relation's signature, a struct's layout.
pub(crate) struct Normalised {
    pub def_index: Vec<usize>,
    pub defs: Vec<Definition>,
    pub sigs: Vec<(usize, Definition)>,
    pub n_defs: usize,
    pub records: Vec<sophia_hash::Record>,
}

/// Normalises `items`, with a relation or struct item `i` standing for the nominal
/// entity `nominal_of[i]`. Shared by `apply` and `propose_text`, so that a
/// proposal computes the ids an edit would store.
pub(crate) fn normalise_items(
    items: &[Item],
    nominal_of: &BTreeMap<usize, Digest>,
) -> Result<Normalised, sophialang_core::normalise::NormaliseError> {
    let def_index: Vec<usize> = (0..items.len())
        .filter(|i| !nominal_of.contains_key(i))
        .collect();
    let renumber = |t: Term| match t {
        Term::Draft(i) => match nominal_of.get(&(i as usize)) {
            Some(n) => Term::Nominal(*n),
            None => Term::Draft(
                def_index
                    .iter()
                    .position(|&j| j == i as usize)
                    .expect("definition item") as u32,
            ),
        },
        t => t,
    };
    let mut defs: Vec<Definition> = def_index
        .iter()
        .map(|&i| items[i].definition().clone().map_terms(&mut { renumber }))
        .collect();
    // A generic function has no member of its own: its methods are.
    let sigs: Vec<(usize, Definition)> = nominal_of
        .keys()
        .filter(|&&i| items[i].nominal_kind() != Some(NominalKind::Generic))
        .map(|&i| {
            (
                i,
                items[i].definition().clone().map_terms(&mut { renumber }),
            )
        })
        .collect();
    let n_defs = defs.len();
    defs.extend(sigs.iter().map(|(_, d)| d.clone()));
    let records = sophialang_core::normalise_batch(&defs, &mut Default::default())?;
    Ok(Normalised {
        def_index,
        defs,
        sigs,
        n_defs,
        records,
    })
}

/// The comment sets of a text's items: of each definition and member, of a
/// generic function's declaration (on its entity), and of each method (under
/// its generic function's name).
#[allow(clippy::too_many_arguments)]
pub(crate) fn comment_sets<B: Backend + Sync>(
    interface: &Interface<B>,
    ns: &str,
    items: &[Item],
    nominal_of: &BTreeMap<usize, Digest>,
    def_index: &[usize],
    sigs: &[(usize, Definition)],
    records: &[sophia_hash::Record],
    comments: &HashMap<String, Comments>,
) -> Result<Vec<CommentSet>, MethodError> {
    let of = |i: usize| comments.get(items[i].name()).cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (k, &i) in def_index.iter().enumerate() {
        let name = match items[i].method_of() {
            Some(g) => methods::generic_of(interface, ns, items, nominal_of, g)?.1,
            None => abs(ns, items[i].name()),
        };
        out.push(CommentSet {
            name,
            target: records[k].id,
            comments: of(i),
        });
    }
    for (s, (i, _)) in sigs.iter().enumerate() {
        out.push(CommentSet {
            name: abs(ns, items[*i].name()),
            target: records[def_index.len() + s].id,
            comments: of(*i),
        });
    }
    for (&i, id) in nominal_of {
        if items[i].nominal_kind() == Some(NominalKind::Generic) {
            out.push(CommentSet {
                name: abs(ns, items[i].name()),
                target: *id,
                comments: of(i),
            });
        }
    }
    Ok(out)
}

impl<B: Backend + Sync> Interface<B> {
    fn parse(&self, ns: &str, text: &str) -> R<(Vec<Item>, Vec<Diagnostic>)> {
        let store = StoreEnv { store: &self.store };
        let env = self.as_read(&store, ns)?;
        sophialang_syntax::parse_text(&env, ns, text, Limits::default())
            .map_err(EditError::Diagnostics)
    }

    /// `env` as this reader's text of namespace `ns` is read: `@index`
    /// counts from the base of the profile it was printed in.
    pub(crate) fn as_read<'e>(
        &self,
        env: &'e dyn sophialang_syntax::Env,
        ns: &str,
    ) -> crate::Result<sophialang_syntax::Based<'e>> {
        let base = self
            .profile_for(ns, sophialang_core::normalise::LANG)?
            .index_base;
        Ok(sophialang_syntax::Based { env, base })
    }

    /// Refuses a text that would change what kind of thing a name is: a
    /// relation and a struct are nominal entities of their kind, and
    /// everything else is content.
    pub(crate) fn check_kind(&self, path: &str, item: &Item, target: Target) -> R<()> {
        let is = match target {
            Target::Content(_) => "a definition".to_string(),
            Target::Nominal(id) => {
                let kind = self.store.nominal(&id)?.map(|n| n.kind);
                format!("a {}", kind.unwrap_or_else(|| "nominal entity".into()))
            }
        };
        let fits = match item.nominal_kind() {
            Some(k) => is == format!("a {}", k.as_str()),
            None => matches!(target, Target::Content(_)),
        };
        if !fits {
            let is = match is.as_str() {
                "a abstract" => "an abstract type",
                is => is,
            };
            return Err(EditError::Refused(format!(
                "`{path}` is {is}; remove the name before giving it something else"
            )));
        }
        Ok(())
    }

    /// Stores parsed items. `edited` is the name being edited and the
    /// version it was read at; `group` the other names that may be updated
    /// (members of the printed recursive group), each with the version the
    /// text token covered: an update expects that version, not a fresh read.
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        at: u64,
        ns: &str,
        items: Vec<Item>,
        warnings: Vec<Diagnostic>,
        edited: Option<(&str, u64)>,
        group: &BTreeMap<String, u64>,
        comments: &HashMap<String, Comments>,
    ) -> R<Written> {
        if let Some((path, expected)) = edited {
            let n = self
                .store
                .resolve(path)?
                .ok_or_else(|| StoreError::NoSuchName(path.into()))?;
            if n.seq != expected {
                return Err(EditError::Conflict {
                    expected,
                    found: n.seq,
                });
            }
        }
        // Every covered name still at its version, before anything is written.
        for (p, &expected) in group {
            let found = self.store.resolve(p)?.map_or(0, |n| n.seq);
            if found != expected {
                return Err(EditError::Conflict { expected, found });
            }
        }
        // Validate every name before writing anything.
        for it in &items {
            // A method's label is no name.
            if it.method_of().is_some() {
                continue;
            }
            let p = abs(ns, it.name());
            sophia_store::validate_path(&p)?;
            // A rule joins its head's relation: refused when that is a
            // generic function a file lays out (SPEC-010 §2).
            if let Some(rel) = head_relation(it.definition()) {
                for n in self.store.read(|tx| tx.names_of(&rel))? {
                    self.refuse_if_laid_out(&n.path)?;
                }
            }
            // A method has no name: its generic function is what is edited.
            if let Some(generic) = it.method_of() {
                if let Term::Nominal(id) = generic {
                    for n in self.store.read(|tx| tx.names_of(id))? {
                        self.refuse_if_laid_out(&n.path)?;
                    }
                }
                continue;
            }
            let is_edited = edited.is_some_and(|(e, _)| e == p);
            if let Some(existing) = self.store.resolve(&p)? {
                self.check_kind(&p, it, existing.target)?;
                // Every name the text would update, not only the edited one:
                // a group's other names may be laid out (SPEC-010 §2).
                self.refuse_if_laid_out(&p)?;
                let ok = is_edited || group.contains_key(&p);
                if !ok {
                    return Err(EditError::Refused(format!(
                        "`{p}` already exists; edit it through its own name"
                    )));
                }
            }
        }

        // Relations and structs: existing nominal entities, or new ones.
        let mut batch = Batch::default();
        let mut nominal_of: BTreeMap<usize, Digest> = BTreeMap::new();
        for (i, it) in items.iter().enumerate() {
            if let Some(kind) = it.nominal_kind() {
                let p = abs(ns, it.name());
                let id = match self.store.resolve(&p)?.map(|n| n.target) {
                    Some(Target::Nominal(id)) => id,
                    _ => {
                        let id = new_entity(kind.as_str());
                        batch.nominals.push((
                            id,
                            sophialang_core::LANG.into(),
                            kind.as_str().into(),
                            p,
                        ));
                        id
                    }
                };
                nominal_of.insert(i, id);
            }
        }
        let Normalised {
            def_index,
            defs,
            sigs,
            n_defs,
            records,
        } = normalise_items(&items, &nominal_of).map_err(|e| EditError::Refused(e.to_string()))?;

        // Names: new ones are added, existing ones updated.
        let mut warnings = warnings;
        let mut replaced: Vec<(Digest, Digest)> = Vec::new();
        for (k, &i) in def_index.iter().enumerate() {
            if items[i].method_of().is_some() {
                continue;
            }
            let p = abs(ns, items[i].name());
            match self.store.resolve(&p)? {
                None => batch.adds.push((p, records[k].id, Visibility::Public)),
                Some(n) => {
                    warnings.extend(self.moved_references(&p, &n, &records[k])?);
                    let expected = match edited {
                        Some((e, v)) if e == p => v,
                        _ => group.get(&p).copied().unwrap_or(n.seq),
                    };
                    if n.target.digest() != records[k].id {
                        replaced.push((n.target.digest(), records[k].id));
                    }
                    batch.moves.push((p, records[k].id, expected));
                }
            }
        }
        // Signatures, layouts and rules join their entities (S-ADR-0009). A
        // new signature or layout replaces the old one.
        for (s, (i, _)) in sigs.iter().enumerate() {
            let rel = nominal_of[i];
            let sig = records[n_defs + s].id;
            for m in self.store.methods(&rel)? {
                let kind = &records[n_defs + s].kind;
                if m != sig && self.store.record(&m)?.is_some_and(|r| r.kind == *kind) {
                    batch.leave.push((rel, m));
                }
            }
            batch.join.push((rel, sig));
        }
        // A rule whose head changed, or that is no longer a rule, leaves the
        // relation it was in.
        for (old, new) in &replaced {
            let kept = records.iter().any(|r| r.id == *old);
            let new_head = records
                .iter()
                .position(|r| r.id == *new)
                .and_then(|k| head_relation(&defs[k]));
            if let Some(rel) = self.rule_relation(old)?
                && !kept
                && new_head != Some(rel)
            {
                batch.leave.push((rel, *old));
            }
        }
        for (k, def) in defs.iter().take(n_defs).enumerate() {
            if let Some(rel) = head_relation(def)
                && self.takes_rules(&rel, &items, &nominal_of)?
            {
                for (old, new) in &replaced {
                    if *new == records[k].id {
                        batch.leave.push((rel, *old));
                    }
                }
                batch.join.push((rel, records[k].id));
            }
        }
        let memberships = methods::memberships(
            self,
            ns,
            &items,
            &nominal_of,
            &def_index,
            &sigs,
            &records,
            &BTreeSet::new(),
            &BTreeSet::new(),
        )
        .map_err(|e| match e {
            MethodError::Store(e) => EditError::Store(e),
            MethodError::Text(m) => EditError::Refused(m),
        })?;
        batch
            .join
            .extend(memberships.join.iter().map(|(g, m, _)| (*g, *m)));
        batch
            .leave
            .extend(memberships.leave.iter().map(|(g, m, _)| (*g, *m)));
        batch.built_ins = memberships.built_ins;
        let targets: Vec<(String, Digest)> = def_index
            .iter()
            .enumerate()
            .filter(|(_, i)| items[**i].method_of().is_none())
            .map(|(k, &i)| (abs(ns, items[i].name()), records[k].id))
            .chain(
                nominal_of
                    .iter()
                    .map(|(&i, id)| (abs(ns, items[i].name()), *id)),
            )
            .collect();
        // What the text says about each definition's comments.
        batch.comments = comment_sets(
            self,
            ns,
            &items,
            &nominal_of,
            &def_index,
            &sigs,
            &records,
            comments,
        )
        .map_err(|e| match e {
            MethodError::Store(e) => EditError::Store(e),
            MethodError::Text(m) => EditError::Refused(m),
        })?;
        let ours: HashSet<Digest> = records.iter().map(|r| r.id).collect();
        batch.records = records;

        #[cfg(test)]
        if let Some(f) = BEFORE_WRITES.with(|h| h.borrow_mut().take()) {
            f();
        }

        // Everything in one transaction, if nothing was written since `at`.
        let report = self.store.apply_batch(at, &batch)?;
        let mut version = 0;
        let mut stale = Vec::new();
        for ((p, ..), rep) in batch.moves.iter().zip(report.moves) {
            if edited.is_some_and(|(e, _)| e == p) {
                version = rep.seq;
            }
            if !rep.unchanged {
                stale.extend(rep.dependants_of_old);
            }
        }
        stale.sort();
        stale.dedup();
        stale.retain(|d| !ours.contains(d));
        Ok(Written {
            version,
            targets,
            warnings,
            stale_dependants: stale,
        })
    }

    /// Whether a rule with `head` joins it: every nominal entity but a
    /// struct, whose head is a constructor call, and an abstract type.
    pub(crate) fn takes_rules(
        &self,
        head: &Digest,
        items: &[Item],
        nominal_of: &BTreeMap<usize, Digest>,
    ) -> Result<bool, StoreError> {
        if let Some((&i, _)) = nominal_of.iter().find(|(_, id)| *id == head) {
            return Ok(!matches!(
                items[i].nominal_kind(),
                Some(NominalKind::Struct | NominalKind::Abstract | NominalKind::Generic)
            ));
        }
        Ok(self
            .store
            .nominal(head)?
            .is_some_and(|n| !["struct", "abstract", "generic"].contains(&n.kind.as_str())))
    }

    /// The relation a stored rule's head names; `None` for anything else.
    pub(crate) fn rule_relation(&self, id: &Digest) -> Result<Option<Digest>, StoreError> {
        let Some(r) = self.store.record(id)? else {
            return Ok(None);
        };
        if r.lang != sophialang_core::LANG {
            return Ok(None);
        }
        let def =
            sophialang_core::definition_of(&r).map_err(|e| StoreError::Codec(e.to_string()))?;
        Ok(head_relation(&def))
    }

    /// Names the text refers to that point at other content than when `path`
    /// was last saved (Daniel's option C, 2026-10-29): the text names
    /// `lib.g`, and `lib.g` was moved or replaced since, so the save takes
    /// the new content. A warning, not a conflict: the text means what it
    /// says now, and the token does not cover references (SPEC-004 §3).
    /// Found in the log since `path`'s version: a name that pointed at one
    /// of the old definition's references and now points at one of the
    /// new definition's.
    fn moved_references(
        &self,
        path: &str,
        old: &sophia_store::NameEntry,
        new: &sophia_hash::Record,
    ) -> R<Vec<Diagnostic>> {
        let Target::Content(old_id) = old.target else {
            return Ok(Vec::new());
        };
        let Some(old_record) = self.store.record(&old_id)? else {
            return Ok(Vec::new());
        };
        let old_refs: HashSet<Digest> = old_record.refs.iter().copied().collect();
        let new_refs: HashSet<Digest> = new.refs.iter().copied().collect();
        if new_refs.is_subset(&old_refs) {
            return Ok(Vec::new());
        }
        let mut moved = BTreeMap::new();
        for e in self.store.read(|tx| tx.log_since(old.seq, usize::MAX))? {
            if matches!(e.op, LogOp::MoveName | LogOp::RemoveName)
                && e.old.is_some_and(|d| old_refs.contains(&d))
                && e.subject != path
            {
                moved.insert(e.subject, ());
            }
        }
        let mut out = Vec::new();
        for name in moved.into_keys() {
            if let Some(Target::Content(d)) = self.store.resolve(&name)?.map(|n| n.target)
                && new_refs.contains(&d)
                && !old_refs.contains(&d)
            {
                out.push(Diagnostic::warning(
                        Default::default(),
                        format!("`{name}` now refers to other content than when `{path}` was last saved; the save uses it"),
                    ));
            }
        }
        Ok(out)
    }

    /// Saves edited text (SPEC-004 §3). For a name: the text is parsed in
    /// the name's namespace and must define that name; other names of its
    /// recursive group may be updated too, and new names may be added. For
    /// the settings node: the reader's profile is replaced.
    /// In a folder store (SPEC-009 §3) the files are the truth: every edit
    /// through the interface is refused; the producer writes with
    /// `Store::replace_files`.
    fn refuse_if_derived(&self) -> R<()> {
        if self.store.is_derived()? {
            return Err(EditError::Refused(
                "this is a folder store: the files are the truth, edit them instead".into(),
            ));
        }
        Ok(())
    }

    /// In a store-truth folder (SPEC-010 §2) a name that a file lays out is
    /// edited through the file: Moonkale splices the edit into the file's
    /// text and writes it with `replace_files_checked`. The error names the
    /// file and its current token.
    fn refuse_if_laid_out(&self, name: &str) -> R<()> {
        match self.store.laid_out(name)? {
            Some((path, token)) => Err(EditError::Store(StoreError::LaidOut { path, token })),
            None => Ok(()),
        }
    }

    pub fn write_text(&self, key: &Key, expected: u64, text: &str) -> R<Written> {
        self.refuse_if_derived()?;
        match key {
            Key::Derived(s) if s == "settings" => self.write_settings(expected, text),
            Key::Derived(s) if s.starts_with("name:") => {
                let path = s[5..].to_string();
                self.refuse_if_laid_out(&path)?;
                let ns = parent_ns(&path).to_string();
                if self.is_query(&path)? {
                    return self.write_query(&path, expected, text);
                }
                let (items, warnings) = self.parse(&ns, text)?;
                let comments = crate::text_comments::of_text(text);
                let mut warnings = warnings;
                warnings.extend(unkept(text, &self.fetch_text(key)?.0));
                let short = last_segment(&path);
                // A text of methods alone defines the generic function it
                // adds to.
                if !items
                    .iter()
                    .any(|i| i.name() == short || method_name(i) == Some(short))
                {
                    return Err(EditError::Diagnostics(vec![Diagnostic::error(
                        Default::default(),
                        format!(
                            "the text must define `{short}`; rename it with a rename, not by editing the text"
                        ),
                    )]));
                }
                planned(|| {
                    // The log position first: whatever is written after it,
                    // from here on, makes the write refuse.
                    let at = self.store.last_seq()?;
                    // The token and the versions it covers, in one read: the
                    // save expects exactly these (G-BUG-15).
                    let (found, covered) =
                        self.store.read(|tx| crate::text_snapshot_in(tx, &path))?;
                    if found != expected {
                        return Err(EditError::Conflict { expected, found });
                    }
                    #[cfg(test)]
                    if let Some(f) = AFTER_TOKEN_CHECK.with(|h| h.borrow_mut().take()) {
                        f();
                    }
                    let group: BTreeMap<String, u64> =
                        covered.into_iter().map(|(p, seq, _)| (p, seq)).collect();
                    let seq = group[&path];
                    let mut w = self.apply(
                        at,
                        &ns,
                        items.clone(),
                        warnings.clone(),
                        Some((&path, seq)),
                        &group,
                        &comments,
                    )?;
                    w.version = self.text_token(&path)?;
                    Ok(w)
                })
            }
            Key::Content(_) => Err(EditError::Refused(
                "a definition is immutable: open it through a name to edit it".into(),
            )),
            _ => Err(EditError::Refused(format!("{key:?} cannot be written"))),
        }
    }

    fn is_query(&self, path: &str) -> R<bool> {
        Ok(match self.store.resolve(path)?.map(|n| n.target) {
            Some(Target::Content(d)) => self
                .store
                .record(&d)?
                .is_some_and(|r| r.lang == sophia_query::canon::LANG),
            _ => false,
        })
    }

    /// Replaces a stored query by edited text: the name moves to the new
    /// query's id, like any edit.
    fn write_query(&self, path: &str, expected: u64, text: &str) -> R<Written> {
        let p = parse_query(text)?;
        // The version the token covered, not a fresh read (G-BUG-15).
        let (found, covered) = self.store.read(|tx| crate::text_snapshot_in(tx, path))?;
        if found != expected {
            return Err(EditError::Conflict { expected, found });
        }
        let seq = covered.iter().find(|c| c.0 == path).map_or(0, |c| c.1);
        let record = self
            .store
            .read(|tx| p.record(tx).map_err(|e| StoreError::Backend(e.to_string())))?;
        let report = self
            .store
            .update(path, &[record], 0, seq)
            .map_err(|e| match e {
                StoreError::Conflict {
                    expected, found, ..
                } => EditError::Conflict { expected, found },
                e => EditError::Store(e),
            })?;
        Ok(Written {
            version: self.text_token(path)?,
            targets: vec![(path.to_string(), p.id)],
            warnings: Vec::new(),
            stale_dependants: report.dependants_of_old,
        })
    }

    /// Creates definitions from text under a namespace. `name` is Moonkale's
    /// relative path of the new node (`a/b` puts the text in sub-namespace `a`).
    /// Returns the key of `name` if the text defines it.
    pub fn create_text(&self, parent: &Key, name: &str, text: &str) -> R<(Key, Written)> {
        self.refuse_if_derived()?;
        let Key::Derived(s) = parent else {
            return Err(EditError::Refused("not a namespace".into()));
        };
        let Some(base) = s.strip_prefix("ns:") else {
            return Err(EditError::Refused("not a namespace".into()));
        };
        let rel = path_from_moonkale(name);
        let full = abs(base, &rel);
        let ns = parent_ns(&full).to_string();
        if looks_like_query(text) {
            let p = parse_query(text)?;
            sophia_query::save(&self.store, &p, Some(&full)).map_err(query_error)?;
            let version = self.text_token(&full)?;
            return Ok((
                Key::name(&full),
                Written {
                    version,
                    targets: vec![(full, p.id)],
                    warnings: Vec::new(),
                    stale_dependants: Vec::new(),
                },
            ));
        }
        let (items, warnings) = self.parse(&ns, text)?;
        if items.is_empty() {
            return Err(EditError::Diagnostics(vec![Diagnostic::error(
                Default::default(),
                "the text defines nothing",
            )]));
        }
        let comments = crate::text_comments::of_text(text);
        let mut warnings = warnings;
        warnings.extend(unkept(text, ""));
        let mut w = planned(|| {
            let at = self.store.last_seq()?;
            self.apply(
                at,
                &ns,
                items.clone(),
                warnings.clone(),
                None,
                &BTreeMap::new(),
                &comments,
            )
        })?;
        let made = if w.targets.iter().any(|(p, _)| *p == full) {
            full
        } else if let Some((p, _)) = w.targets.first() {
            p.clone()
        } else if items.iter().any(|i| {
            let built_in =
                matches!(i.method_of(), Some(Term::Nominal(g)) if extensible(g).is_some());
            built_in || method_name(i) == Some(last_segment(&full))
        }) && self.store.resolve(&full)?.is_some()
        {
            // Methods alone, added to a generic function by its name, or
            // to a built-in under a name in the text's namespace.
            full
        } else {
            return Err(EditError::Diagnostics(vec![Diagnostic::error(
                Default::default(),
                "the text adds methods only; save them under their generic function's name",
            )]));
        };
        w.version = self.text_token(&made)?;
        Ok((Key::name(&made), w))
    }

    /// Creates an empty namespace.
    pub fn create_dir(&self, parent: &Key, name: &str) -> R<Key> {
        self.refuse_if_derived()?;
        let Key::Derived(s) = parent else {
            return Err(EditError::Refused("not a namespace".into()));
        };
        let Some(base) = s.strip_prefix("ns:") else {
            return Err(EditError::Refused("not a namespace".into()));
        };
        let full = abs(base, &path_from_moonkale(name));
        sophia_store::validate_path(&full)?;
        self.store.set_settings(
            &format!("ns/{full}"),
            &[(format!("ns/{full}"), Some(String::new()))],
        )?;
        Ok(Key::ns(&full))
    }

    /// Moves a name to `to`, Moonkale's path relative to the source root.
    pub fn rename(&self, key: &Key, to: &str) -> R<Key> {
        self.refuse_if_derived()?;
        let Key::Derived(s) = key else {
            return Err(EditError::Refused("only names can be renamed".into()));
        };
        let Some(from) = s.strip_prefix("name:") else {
            return Err(EditError::Refused("only names can be renamed".into()));
        };
        self.refuse_if_laid_out(from)?;
        let to = path_from_moonkale(to);
        self.store.rename(from, &to, None)?;
        Ok(Key::name(&to))
    }

    /// Removes a name; the definition stays.
    pub fn delete(&self, key: &Key) -> R<()> {
        self.refuse_if_derived()?;
        let Key::Derived(s) = key else {
            return Err(EditError::Refused("only names can be deleted".into()));
        };
        if let Some(p) = s.strip_prefix("name:") {
            self.refuse_if_laid_out(p)?;
            self.store.remove(p, None)?;
            return Ok(());
        }
        if let Some(p) = s.strip_prefix("ns:") {
            if p.is_empty() {
                return Err(EditError::Refused(
                    "the root namespace cannot be deleted".into(),
                ));
            }
            // `names_under` includes the name equal to `p`, which is not inside it.
            if self
                .store
                .read(|tx| tx.names_under(p, 2))?
                .iter()
                .all(|n| n.path == p)
            {
                // Its empty sub-namespaces go with it (Fable S-9).
                let mut rows = vec![(format!("ns/{p}"), None)];
                for (k, _) in self.store.read(|tx| tx.meta_prefix(&format!("ns/{p}.")))? {
                    rows.push((k, None));
                }
                self.store.set_settings(&format!("ns/{p}"), &rows)?;
                return Ok(());
            }
            return Err(EditError::Refused(
                "a namespace with names cannot be deleted".into(),
            ));
        }
        Err(EditError::Refused(format!("{key:?} cannot be deleted")))
    }

    /// Refuses a setting nothing reads (unless it is stored already) and a
    /// `based_on` that leads back to the profile itself.
    fn check_settings(
        &self,
        mine: &str,
        old: &BTreeMap<String, String>,
        rows: &BTreeMap<String, String>,
    ) -> R<()> {
        const KNOWN: [&str; 7] = [
            "based_on",
            "view",
            "blocks",
            "kw.function",
            "type.annotation",
            "operators",
            "index.base",
        ];
        let refuse = |m: String| {
            Err(EditError::Diagnostics(vec![Diagnostic::error(
                Default::default(),
                m,
            )]))
        };
        if let Some(k) = rows
            .keys()
            .find(|k| !KNOWN.contains(&k.as_str()) && !old.contains_key(*k))
        {
            return refuse(format!("unknown setting `{k}`: use {}", KNOWN.join(", ")));
        }
        let mut parent = rows.get("based_on").cloned();
        let mut seen = HashSet::new();
        while let Some(p) = parent {
            if p == mine {
                return refuse("`based_on` leads back to this profile".into());
            }
            if !seen.insert(p.clone()) {
                break;
            }
            parent = profiles::own_settings(&self.store, &p)?.remove("based_on");
        }
        Ok(())
    }

    fn write_settings(&self, expected: u64, text: &str) -> R<Written> {
        let found = self.settings_version()?;
        if found != expected {
            return Err(EditError::Conflict { expected, found });
        }
        let rows = sophialang_syntax::profile::parse_settings(text)
            .map_err(|m| EditError::Diagnostics(vec![Diagnostic::error(Default::default(), m)]))?;
        let mine = self.personal_profile();
        let old = profiles::own_settings(&self.store, &mine)?;
        self.check_settings(&mine, &old, &rows)?;
        let mut changes: Vec<(String, Option<String>)> = old
            .keys()
            .filter(|k| !rows.contains_key(*k))
            .map(|k| (format!("profile/{mine}/{k}"), None))
            .collect();
        changes.extend(
            rows.iter()
                .map(|(k, v)| (format!("profile/{mine}/{k}"), Some(v.clone()))),
        );
        changes.push((
            format!("reader/{}/default", self.reader),
            Some(mine.clone()),
        ));
        let version = found + 1;
        changes.push((
            format!("settings-version/{}", self.reader),
            Some(version.to_string()),
        ));
        // The version check and the write are one transaction (S-14).
        let key = format!("settings-version/{}", self.reader);
        match self
            .store
            .set_settings_if(&format!("reader/{}", self.reader), &changes, &key, found)
        {
            Err(StoreError::Conflict { found, .. }) => {
                return Err(EditError::Conflict { expected, found });
            }
            r => {
                r?;
            }
        }
        Ok(Written {
            version,
            targets: Vec::new(),
            warnings: Vec::new(),
            stale_dependants: Vec::new(),
        })
    }

    /// Loads the sample program (SPEC-004 §9) under `sample.*`, with its
    /// relations as nominal entities and their members attached.
    pub fn load_sample(&self) -> Result<(), StoreError> {
        use sophialang_core::samples;
        let (names, defs): (Vec<_>, Vec<Definition>) = samples::program().into_iter().unzip();
        let records = sophialang_core::normalise_batch(&defs, &mut Default::default())
            .map_err(|e| StoreError::Backend(e.to_string()))?;
        let new: Vec<(String, usize, Visibility)> = names
            .iter()
            .enumerate()
            .filter(|(_, n)| self.store.resolve(n).ok().flatten().is_none())
            .map(|(i, n)| (n.to_string(), i, Visibility::Public))
            .collect();
        self.store.add(&records, &new)?;
        for (path, kind, id) in samples::nominals() {
            self.store
                .ensure_nominal(id, sophialang_core::LANG, kind.as_str(), path)?;
            if self.store.resolve(path)?.is_none() {
                self.store
                    .alias(path, Target::Nominal(id), Visibility::Public)?;
            }
        }
        for (rel, i) in samples::memberships() {
            self.store.add_method(&rel, &records[i].id)?;
        }
        for b in sophialang_syntax::resolve::BUILTINS {
            let kind = sophialang_syntax::resolve::builtin_kind(b).as_str();
            self.store
                .ensure_nominal(samples::builtin(b), sophialang_core::LANG, kind, b)?;
        }
        Ok(())
    }
}

// Run once between `write_text`'s token check and its writes, so a test can
// put another client's edit into that window (Gemini review G-BUG-15).
#[cfg(test)]
thread_local! {
    static BEFORE_WRITES: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    static AFTER_TOKEN_CHECK: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use sophia_store::sqlite::Sqlite;

    /// G-BUG-15: another client edits `odd` after the token of `even` was
    /// checked; saving `even`'s group must conflict, not overwrite `odd`.
    #[test]
    fn a_group_edit_inside_the_token_window_conflicts() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("s");
        let i = Interface::open(Sqlite::open(&db).unwrap(), "daniel").unwrap();
        i.load_sample().unwrap();
        let other = Interface::open(Sqlite::open(&db).unwrap(), "other").unwrap();
        let (even_text, token) = i.fetch_text(&Key::name("sample.even")).unwrap();
        let (odd_text, odd_token) = other.fetch_text(&Key::name("sample.odd")).unwrap();
        AFTER_TOKEN_CHECK.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                other
                    .write_text(
                        &Key::name("sample.odd"),
                        odd_token,
                        &odd_text.replace("zero => false", "zero => false == false"),
                    )
                    .unwrap();
            }))
        });
        let r = i.write_text(
            &Key::name("sample.even"),
            token,
            &even_text.replace("zero => true", "zero => true == true"),
        );
        assert!(
            AFTER_TOKEN_CHECK.with(|h| h.borrow().is_none()),
            "the hook ran"
        );
        assert!(matches!(r, Err(EditError::Conflict { .. })), "{r:?}");
        let (odd_now, _) = i.fetch_text(&Key::name("sample.odd")).unwrap();
        assert!(
            odd_now.contains("false == false"),
            "the other client's edit survives:\n{odd_now}"
        );
    }

    /// B-098: an edit of a group member after every check, just before the
    /// writes, gets a conflict and nothing of the save is written.
    #[test]
    fn a_group_edit_after_the_checks_conflicts_and_writes_nothing() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("s");
        let i = Interface::open(Sqlite::open(&db).unwrap(), "daniel").unwrap();
        i.load_sample().unwrap();
        let other = Interface::open(Sqlite::open(&db).unwrap(), "other").unwrap();
        let even = Key::name("sample.even");
        let (even_text, token) = i.fetch_text(&even).unwrap();
        let after_other = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = after_other.clone();
        BEFORE_WRITES.with(|h| {
            *h.borrow_mut() = Some(Box::new(move || {
                let (odd, odd_token) = other.fetch_text(&Key::name("sample.odd")).unwrap();
                other
                    .write_text(
                        &Key::name("sample.odd"),
                        odd_token,
                        &odd.replace("zero => false", "zero => false == false"),
                    )
                    .unwrap();
                seen.set(other.store().last_seq().unwrap());
            }))
        });
        // The save changes the group and adds a name.
        let text = format!(
            "{}\nfunction helper(x::Int64)::Int64\n    x\nend\n",
            even_text.replace("zero => true", "zero => true == true")
        );
        let r = i.write_text(&even, token, &text);
        assert!(matches!(r, Err(EditError::Conflict { .. })), "{r:?}");
        assert_eq!(i.store().last_seq().unwrap(), after_other.get());
        assert!(i.store().resolve("sample.helper").unwrap().is_none());
        // The other client's edit moved the whole group; ours did not.
        let now = i.fetch_text(&even).unwrap().0;
        assert!(now.contains("false == false"), "{now}");
        assert!(!now.contains("true == true"), "{now}");
    }
}
