//! A store built from source files (SPEC-012 §4): the files are the truth,
//! and each build replaces what the last one named, in one transaction. See
//! `source_build.md`.

use std::collections::{BTreeMap, BTreeSet};

use sophia_hash::{Digest, NominalId, Record};

use crate::comment_sets::CommentSet;
use crate::folder::{MODE_DERIVED, MODE_KEY};
use crate::logic::validate_path;
use crate::{
    Backend, LineageEntry, LogOp, NameEntry, Nominal, RelationEntry, Store, StoreError, Target,
    Visibility,
};

type Result<T> = std::result::Result<T, StoreError>;

/// Set in a store that `replace_sources` made.
pub const SOURCES_KEY: &str = "store/sources";

/// A nominal entity the files define, with its current members.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRelation {
    pub path: String,
    pub lang: String,
    pub kind: String,
    pub id: NominalId,
    /// Indices into [`SourceBuild::records`].
    pub members: Vec<usize>,
}

/// Everything a tree of source files defines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceBuild {
    pub records: Vec<Record>,
    /// (full name, index into `records`).
    pub names: Vec<(String, usize)>,
    pub relations: Vec<SourceRelation>,
    /// The methods the files give built-in operators and functions, as
    /// indices into [`SourceBuild::records`]. A built-in has no name of its
    /// own; its entity is one of [`SourceBuild::built_ins`].
    pub built_in_members: Vec<(NominalId, Vec<usize>)>,
    /// The comments of the definitions that have any.
    pub comments: Vec<CommentSet>,
    /// The language's own entities: (id, language, kind, label).
    pub built_ins: Vec<(NominalId, String, String, String)>,
}

/// What a build changed. Names are full names, sorted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceReport {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// (name, old id, new id).
    pub changed: Vec<(String, Digest, Digest)>,
    pub records_added: usize,
    pub records_removed: usize,
    pub members_changed: usize,
}

impl<B: Backend> Store<B> {
    /// Whether the store was made by [`Store::replace_sources`].
    pub fn is_from_sources(&self) -> Result<bool> {
        Ok(self.meta(SOURCES_KEY)?.is_some())
    }

    /// Makes the store hold what `build` defines and nothing else that is
    /// named: names, relations and members are added, moved and removed, and
    /// records nothing reaches any more are collected. One transaction; an
    /// error changes nothing. The store is marked derived, so that nobody
    /// edits it past the files. Refused for a store with names of its own.
    pub fn replace_sources(&self, build: &SourceBuild) -> Result<SourceReport> {
        let mut wanted: BTreeMap<&str, Target> = BTreeMap::new();
        let record = |i: usize| {
            build
                .records
                .get(i)
                .map(|r| r.id)
                .ok_or_else(|| StoreError::NotFound(format!("record index {i}")))
        };
        let mut targets: Vec<(&str, Target)> = Vec::new();
        for (path, i) in &build.names {
            targets.push((path, Target::Content(record(*i)?)));
        }
        for r in &build.relations {
            targets.push((&r.path, Target::Nominal(r.id)));
        }
        for (path, target) in targets {
            validate_path(path)?;
            if wanted.insert(path, target).is_some() {
                return Err(StoreError::NameExists(path.into()));
            }
        }
        self.backend().write(|tx| {
            let old = tx.names_under("", usize::MAX)?;
            if tx.meta(SOURCES_KEY)?.is_none() && (!old.is_empty() || tx.meta(MODE_KEY)?.is_some())
            {
                return Err(StoreError::NotFromSources);
            }
            for (key, value) in [(SOURCES_KEY, &b"1"[..]), (MODE_KEY, MODE_DERIVED)] {
                if tx.meta(key)?.as_deref() != Some(value) {
                    tx.set_meta(key, value)?;
                }
            }
            let mut report = SourceReport::default();
            let mut seeds: Vec<Digest> = Vec::new();

            let entities = build.built_ins.iter().map(|(id, l, k, p)| (id, l, k, p));
            let ours = build
                .relations
                .iter()
                .map(|r| (&r.id, &r.lang, &r.kind, &r.path));
            for (id, lang, kind, label) in entities.chain(ours) {
                if tx.nominal(id)?.is_none() {
                    let seq = self.log(tx, LogOp::NewNominal, label.clone(), None, Some(*id))?;
                    tx.put_nominal(&Nominal {
                        id: *id,
                        lang: lang.clone(),
                        kind: kind.clone(),
                        label: label.clone(),
                        created_seq: seq,
                        version: seq,
                    })?;
                    tx.set_meta(&format!("nominal-index/{}", id.to_hex()), b"")?;
                }
            }
            report.records_added = self.put_new(tx, &build.records)?;
            self.check_components(tx, &build.records)?;

            // Names.
            let mut present: BTreeSet<&str> = BTreeSet::new();
            for n in &old {
                let new = wanted.get(n.path.as_str());
                if new == Some(&n.target) {
                    present.insert(&n.path);
                    continue;
                }
                if matches!(n.target, Target::Content(_)) {
                    seeds.push(n.target.digest());
                }
                let Some(new) = new else {
                    let was = Some(n.target.digest());
                    self.log(tx, LogOp::RemoveName, n.path.clone(), was, None)?;
                    tx.remove_name(&n.path)?;
                    report.removed.push(n.path.clone());
                    continue;
                };
                present.insert(&n.path);
                let (from, to) = (n.target.digest(), new.digest());
                let seq = self.log(tx, LogOp::MoveName, n.path.clone(), Some(from), Some(to))?;
                tx.put_name(&NameEntry {
                    target: *new,
                    seq,
                    ..n.clone()
                })?;
                if let (Target::Content(_), Target::Content(_)) = (n.target, new) {
                    for lineage in tx.lineages_of(&from)? {
                        tx.put_lineage(&LineageEntry {
                            lineage,
                            id: to,
                            seq,
                            supersedes: Some(from),
                        })?;
                    }
                }
                report.changed.push((n.path.clone(), from, to));
            }
            for (path, target) in &wanted {
                if present.contains(path) {
                    continue;
                }
                let id = target.digest();
                let seq = self.log(tx, LogOp::AddName, path.to_string(), None, Some(id))?;
                tx.put_name(&NameEntry {
                    path: path.to_string(),
                    target: *target,
                    visibility: Visibility::Public,
                    seq,
                })?;
                report.added.push(path.to_string());
            }
            for target in wanted.values() {
                if let Target::Content(id) = target
                    && tx.lineages_of(id)?.is_empty()
                {
                    tx.put_lineage(&LineageEntry {
                        lineage: *id,
                        id: *id,
                        seq: tx.last_seq()?,
                        supersedes: None,
                    })?;
                }
            }

            // Members: a relation the files no longer define loses all of its.
            let mut members: BTreeMap<NominalId, BTreeSet<Digest>> = BTreeMap::new();
            for id in tx.nominal_ids()? {
                members.insert(id, BTreeSet::new());
            }
            let ours = build.relations.iter().map(|r| (&r.id, &r.members));
            let built_in = build.built_in_members.iter().map(|(id, m)| (id, m));
            for (id, wanted) in ours.chain(built_in) {
                let ids = wanted.iter().map(|i| record(*i));
                members.insert(*id, ids.collect::<Result<_>>()?);
            }
            for (id, wanted) in members {
                let current = tx.relation(&id)?;
                let have: BTreeSet<Digest> = current.iter().map(|e| e.member).collect();
                let mut version = None;
                for mut e in current {
                    if wanted.contains(&e.member) {
                        continue;
                    }
                    let gone = Some(e.member);
                    let seq = self.log(tx, LogOp::RemoveMethod, id.to_hex(), gone, None)?;
                    e.removed_seq = Some(seq);
                    seeds.push(e.member);
                    tx.put_relation(&e)?;
                    version = Some(seq);
                    report.members_changed += 1;
                }
                for m in wanted.difference(&have) {
                    let seq = self.log(tx, LogOp::AddMethod, id.to_hex(), None, Some(*m))?;
                    tx.put_relation(&RelationEntry {
                        nominal: id,
                        member: *m,
                        added_seq: seq,
                        removed_seq: None,
                    })?;
                    version = Some(seq);
                    report.members_changed += 1;
                }
                if let (Some(version), Some(n)) = (version, tx.nominal(&id)?) {
                    tx.put_nominal(&Nominal { version, ..n })?;
                }
            }
            self.replace_comments(tx, &build.comments)?;
            report.records_removed = self.collect(tx, seeds)?;
            Ok(report)
        })
    }
}
