//! Outside edits of a generated sophialang file as proposals (SPEC-010 §5):
//! `propose_text` parses the edited text and reports what it would change,
//! without writing. See `propose.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use sophia_hash::Digest;
use sophia_store::{
    Backend, Batch, CommentSet, Comments, FileProposal, FileReport, Proposal, StoreError, Target,
    Visibility,
};
use sophialang_syntax::comments::HEAD_END;
use sophialang_syntax::{Diagnostic, Item, Limits, Severity};

use crate::edit::comment_sets;
use crate::edit::{Normalised, abs, head_relation, new_entity, normalise_items, planned};
use crate::generic_text::{self as methods, MethodError};
use crate::{EditError, ExportedFile, Interface, Result, StoreEnv, Written};
use sophialang_core::Term;

/// What `propose_text` found; nothing was written.
#[derive(Debug, Default)]
pub struct TextProposal {
    /// One `FileProposal` whose `path` is the namespace, unless the text
    /// has errors. `conflicts` holds (namespace, given token, current
    /// export token) when the namespace changed since it was exported.
    /// `report` counts what the file says; `error` is a refusal an edit
    /// would raise (`LaidOut`, `NameClaimed`, `NameExists`, `InvalidPath`).
    pub proposal: Proposal,
    /// Names the accept renames, (from, to): a removed and an added name
    /// that alone share a target. They are in neither list of the
    /// `FileProposal`.
    pub renames: Vec<(String, String)>,
    /// Names whose comments the accept changes, sorted.
    pub comments: Vec<String>,
    /// Parse and normalisation errors (then `proposal.files` is empty),
    /// and the parser's warnings. Ranges are into the text.
    pub diagnostics: Vec<Diagnostic>,
}

impl TextProposal {
    /// The text says what the store holds: no conflict, no error, and no
    /// name or membership would change (SPEC-010 acceptance 3).
    pub fn changes_nothing(&self) -> bool {
        let p = &self.proposal;
        p.conflicts.is_empty()
            && p.error.is_none()
            && !self
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
            && p.generics_added.is_empty()
            && p.generics_removed.is_empty()
            && self.renames.is_empty()
            && self.comments.is_empty()
            && p.files.iter().all(|f| {
                f.names_added.is_empty()
                    && f.names_removed.is_empty()
                    && f.names_retargeted.is_empty()
                    && f.members_added.is_empty()
                    && f.members_removed.is_empty()
            })
    }
}

/// Why a text cannot be applied: a store refusal, or text the normaliser
/// rejects.
enum Refusal {
    Store(StoreError),
    Text(Diagnostic),
}

impl From<MethodError> for Refusal {
    fn from(e: MethodError) -> Self {
        match e {
            MethodError::Store(e) => Refusal::Store(e),
            MethodError::Text(m) => Refusal::Text(Diagnostic::error(Default::default(), m)),
        }
    }
}

impl From<StoreError> for Refusal {
    fn from(e: StoreError) -> Self {
        Refusal::Store(e)
    }
}

/// A stand-in id for a relation or struct the text introduces. The real one
/// is random (`Store::new_nominal`), so records that refer to a new entity
/// get other ids when the edit is made.
fn provisional_entity(kind: &str, path: &str) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(b"sophia-proposal-relation-v1");
    h.update(path.as_bytes());
    sophia_hash::merkle::nominal_id(sophialang_core::LANG, kind, h.finalize().as_bytes())
}

impl<B: Backend + Sync> Interface<B> {
    /// What saving `text` as the generated file of `namespace` would change
    /// (SPEC-010 §5): the text is parsed with Sophia's parser in the
    /// namespace and compared with the namespace's current export. `token`
    /// is the export token Moonkale kept as the file's marker; a different
    /// current token is a conflict. Writes nothing and takes no lock: the
    /// comparison is made again while the store changes during it.
    pub fn propose_text(&self, namespace: &str, text: &str, token: u64) -> Result<TextProposal> {
        if self.store.is_derived()? {
            return Err(StoreError::Derived);
        }
        for _ in 0..8 {
            let seq = self.store.last_seq()?;
            let (out, _) = self.plan_text(namespace, text, token, provisional_entity)?;
            if self.store.last_seq()? == seq {
                return Ok(out);
            }
        }
        Err(StoreError::Backend(format!(
            "proposal for {namespace:?}: the store kept changing"
        )))
    }

    /// Applies what [`propose_text`](Self::propose_text) reports at this
    /// moment, in one transaction (SPEC-010 §8): names are added,
    /// retargeted, renamed and removed (SR-155), and memberships follow.
    /// A stale token, or anything the proposal refuses, writes nothing. The
    /// version of the result is the namespace's new export token.
    pub fn accept_text(
        &self,
        namespace: &str,
        text: &str,
        token: u64,
    ) -> std::result::Result<Written, EditError> {
        if self.store.is_derived()? {
            return Err(StoreError::Derived.into());
        }
        planned(|| {
            let at = self.store.last_seq()?;
            let (out, batch) =
                self.plan_text(namespace, text, token, |kind, _| new_entity(kind))?;
            if let Some(&(_, expected, found)) = out.proposal.conflicts.first() {
                return Err(EditError::Conflict { expected, found });
            }
            if out
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
            {
                return Err(EditError::Diagnostics(out.diagnostics));
            }
            if let Some(e) = out.proposal.error {
                return Err(e.into());
            }
            let report = self.store.apply_batch(at, &batch)?;

            let mut warnings = out.diagnostics;
            let ours: HashSet<Digest> = batch.records.iter().map(|r| r.id).collect();
            let mut stale: Vec<Digest> = report
                .moves
                .into_iter()
                .flat_map(|m| m.dependants_of_old)
                .collect();
            // Replaced content's users that the text does not rewrite.
            stale.retain(|d| !ours.contains(d));
            for (name, gone) in out.proposal.files.iter().flat_map(|f| &f.names_removed) {
                let users = self.store.read(|tx| {
                    if !tx.names_of(gone)?.is_empty() {
                        return Ok(Vec::new());
                    }
                    let mut users = tx.dependants(gone)?;
                    if tx.nominal(gone)?.is_some() {
                        users.extend(tx.nominal_dependants(gone)?);
                    }
                    // Only those someone can open: old versions have no name.
                    let mut named = Vec::new();
                    for d in users {
                        if !tx.names_of(&d)?.is_empty() {
                            named.push(d);
                        }
                    }
                    Ok(named)
                })?;
                if !users.is_empty() {
                    warnings.push(Diagnostic::warning(
                        Default::default(),
                        format!(
                            "`{name}` was removed; {} definitions still refer to it and print it unnamed",
                            users.len()
                        ),
                    ));
                    stale.extend(users);
                }
            }
            stale.sort();
            stale.dedup();
            let mut targets: Vec<(String, Digest)> = batch
                .moves
                .iter()
                .map(|(p, id, _)| (p.clone(), *id))
                .chain(batch.adds.iter().map(|(p, id, _)| (p.clone(), *id)))
                .chain(batch.nominals.iter().map(|(id, .., p)| (p.clone(), *id)))
                .collect();
            targets.sort();
            Ok(Written {
                version: self.export(namespace)?.token,
                targets,
                warnings,
                stale_dependants: stale,
            })
        })
    }

    /// The proposal for `text`, and the batch that applies it.
    /// `entity` draws the id of a relation or struct the text introduces.
    fn plan_text(
        &self,
        namespace: &str,
        text: &str,
        token: u64,
        entity: impl Fn(&str, &str) -> Digest,
    ) -> Result<(TextProposal, Batch)> {
        let (file, old) = self.export_with_targets(namespace)?;
        let mut out = TextProposal::default();
        let mut batch = Batch::default();
        if file.token != token {
            out.proposal
                .conflicts
                .push((namespace.to_string(), token, file.token));
        }
        let store = StoreEnv { store: &self.store };
        let env = self.as_read(&store, namespace)?;
        let items = match sophialang_syntax::parse_text(&env, namespace, text, Limits::default()) {
            Ok((items, warnings)) => {
                out.diagnostics = warnings;
                items
            }
            Err(errors) => {
                out.diagnostics = errors;
                return Ok((out, batch));
            }
        };
        let aliases: HashSet<&str> = file.aliases.iter().map(|(a, _)| a.as_str()).collect();
        let mut fp = FileProposal {
            path: namespace.to_string(),
            text_changed: text != file.text,
            ..FileProposal::default()
        };
        // The head's closing line may be written by hand: it is honoured.
        let written = format!("{}\n{HEAD_END}\n", file.text);
        out.diagnostics
            .extend(sophialang_syntax::comments::unkept(text, &written));
        let comments = crate::text_comments::of_text(text);
        match self.diff_items(
            namespace, &items, &comments, &old, &aliases, &entity, &mut fp, &mut batch,
        ) {
            Ok(report) => {
                // The text is the whole namespace, so it says what the
                // namespace's own comments are.
                batch.comments.push(CommentSet::of_namespace(
                    namespace,
                    crate::text_comments::of_namespace(text),
                ));
                out.renames = batch.renames.clone();
                for set in &batch.comments {
                    if self.store.comments(&set.name, &set.target)? != set.comments {
                        out.comments.push(set.name.clone());
                    }
                }
                out.comments.sort();
                out.proposal.report = Some(report);
                out.proposal.files.push(fp);
            }
            Err(Refusal::Store(StoreError::Backend(e))) => return Err(StoreError::Backend(e)),
            Err(Refusal::Store(e)) => {
                out.proposal.error = Some(e);
                out.proposal.files.push(fp);
            }
            Err(Refusal::Text(d)) => out.diagnostics.push(d),
        }
        Ok((out, batch))
    }

    /// The namespace's export and the target of each name it covers
    /// (printed names and aliases), read at one log position.
    fn export_with_targets(
        &self,
        namespace: &str,
    ) -> Result<(ExportedFile, BTreeMap<String, Target>)> {
        for _ in 0..8 {
            let seq = self.store.last_seq()?;
            let file = self.export(namespace)?;
            let (targets, now) = self.store.read(|tx| {
                let mut m = BTreeMap::new();
                for n in file
                    .spans
                    .iter()
                    .map(|(n, _, _)| n)
                    .chain(file.aliases.iter().map(|(a, _)| a))
                {
                    if let Some(e) = tx.name(n)? {
                        m.insert(n.clone(), e.target);
                    }
                }
                Ok((m, tx.last_seq()?))
            })?;
            if now == seq {
                return Ok((file, targets));
            }
        }
        Err(StoreError::Backend(format!(
            "proposal for {namespace:?}: the namespace kept changing"
        )))
    }

    fn laid_out_refusal(&self, name: &str) -> std::result::Result<(), Refusal> {
        match self.store.laid_out(name)? {
            Some((path, token)) => Err(Refusal::Store(StoreError::LaidOut { path, token })),
            None => Ok(()),
        }
    }

    /// Fills `fp` with the names and memberships the items change against
    /// `old` (the export's names), and `batch` with the writes that make
    /// them, refusing as `apply` would.
    #[allow(clippy::too_many_arguments)]
    fn diff_items(
        &self,
        ns: &str,
        items: &[Item],
        comments: &HashMap<String, Comments>,
        old: &BTreeMap<String, Target>,
        aliases: &HashSet<&str>,
        entity: &dyn Fn(&str, &str) -> Digest,
        fp: &mut FileProposal,
        batch: &mut Batch,
    ) -> std::result::Result<FileReport, Refusal> {
        // The refusals of `apply`, with the file's names as the group that
        // may be updated.
        for it in items {
            let p = abs(ns, it.name());
            if it.method_of().is_none() {
                sophia_store::validate_path(&p)?;
            }
            if let Some(rel) = head_relation(it.definition()) {
                for n in self.store.read(|tx| tx.names_of(&rel))? {
                    self.laid_out_refusal(&n.path)?;
                }
            }
            if let Some(generic) = it.method_of() {
                if let Term::Nominal(id) = generic {
                    for n in self.store.read(|tx| tx.names_of(id))? {
                        self.laid_out_refusal(&n.path)?;
                    }
                }
                continue;
            }
            if let Some(existing) = self.store.resolve(&p)? {
                self.laid_out_refusal(&p)?;
                match (it.nominal_kind(), existing.target) {
                    (_, target) if self.check_kind(&p, it, target).is_err() => {
                        return Err(StoreError::NameExists(p).into());
                    }
                    (Some(_), Target::Nominal(_)) => {}
                    _ if old.contains_key(&p) => {}
                    _ => {
                        return Err(StoreError::NameClaimed {
                            name: p,
                            owner: String::new(),
                        }
                        .into());
                    }
                }
            }
        }

        let mut nominal_of: BTreeMap<usize, Digest> = BTreeMap::new();
        let mut provisional: BTreeSet<Digest> = BTreeSet::new();
        for (i, it) in items.iter().enumerate() {
            if let Some(kind) = it.nominal_kind() {
                let p = abs(ns, it.name());
                let id = match self.store.resolve(&p)?.map(|n| n.target) {
                    Some(Target::Nominal(id)) => id,
                    _ => {
                        let id = entity(kind.as_str(), &p);
                        provisional.insert(id);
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
        } = normalise_items(items, &nominal_of)
            .map_err(|e| Refusal::Text(Diagnostic::error(Default::default(), e.to_string())))?;

        // Names.
        let mut defined: BTreeSet<String> = BTreeSet::new();
        for (k, &i) in def_index.iter().enumerate() {
            if items[i].method_of().is_some() {
                continue;
            }
            let p = abs(ns, items[i].name());
            let id = records[k].id;
            match self.store.resolve(&p)? {
                None => fp.names_added.push((p.clone(), id)),
                Some(n) if n.target.digest() != id => {
                    fp.names_retargeted.push((p.clone(), n.target.digest(), id));
                    batch.moves.push((p.clone(), id, n.seq));
                }
                Some(_) => {}
            }
            defined.insert(p);
        }
        for (&i, id) in &nominal_of {
            let p = abs(ns, items[i].name());
            if provisional.contains(id) {
                fp.names_added.push((p.clone(), *id));
            }
            defined.insert(p);
        }
        for (p, t) in old {
            if !defined.contains(p) && !aliases.contains(p.as_str()) {
                fp.names_removed.push((p.clone(), t.digest()));
            }
        }
        // A removed and an added name that alone share a target are one
        // rename.
        let alone =
            |list: &[(String, Digest)], t: Digest| list.iter().filter(|x| x.1 == t).count() == 1;
        let renames: Vec<(String, String)> = fp
            .names_removed
            .iter()
            .filter(|(_, t)| alone(&fp.names_removed, *t) && alone(&fp.names_added, *t))
            .filter_map(|(from, t)| {
                let to = fp.names_added.iter().find(|x| x.1 == *t)?;
                Some((from.clone(), to.0.clone()))
            })
            .collect();
        for (from, to) in &renames {
            fp.names_removed.retain(|x| x.0 != *from);
            fp.names_added.retain(|x| x.0 != *to);
        }
        batch.renames = renames;
        batch.removes = fp.names_removed.iter().map(|x| x.0.clone()).collect();
        batch.adds = fp
            .names_added
            .iter()
            .filter(|(_, id)| !provisional.contains(id))
            .map(|(p, id)| (p.clone(), *id, Visibility::Public))
            .collect();

        // Memberships: a signature or layout replaces the old one; a rule
        // joins its head's relation and replaces its own old version.
        let relation_name = |rel: &Digest| -> std::result::Result<String, Refusal> {
            if let Some((&i, _)) = nominal_of.iter().find(|(_, id)| *id == rel) {
                return Ok(abs(ns, items[i].name()));
            }
            let names = self.store.read(|tx| tx.names_of(rel))?;
            Ok(names
                .into_iter()
                .map(|n| n.path)
                .min()
                .unwrap_or_else(|| rel.to_hex()))
        };
        let methods_of = |rel: &Digest| -> std::result::Result<Vec<Digest>, Refusal> {
            if provisional.contains(rel) {
                Ok(Vec::new())
            } else {
                Ok(self.store.methods(rel)?)
            }
        };
        for (s, (i, _)) in sigs.iter().enumerate() {
            let rel = nominal_of[i];
            let sig = records[n_defs + s].id;
            let name = abs(ns, items[*i].name());
            let methods = methods_of(&rel)?;
            if !methods.contains(&sig) {
                fp.members_added.push((name.clone(), sig));
                batch.join.push((rel, sig));
            }
            for m in methods {
                let kind = &records[n_defs + s].kind;
                if m != sig && self.store.record(&m)?.is_some_and(|r| r.kind == *kind) {
                    fp.members_removed.push((name.clone(), m));
                    batch.leave.push((rel, m));
                }
            }
        }
        for (k, def) in defs.iter().take(n_defs).enumerate() {
            // A rule that leaves its relation, by a new head or by being
            // no rule any more.
            let p = abs(ns, items[def_index[k]].name());
            let head = head_relation(def);
            if let Some((_, o, _)) = fp.names_retargeted.iter().find(|(q, _, _)| *q == p)
                && let Some(left) = self.rule_relation(o)?
                && head != Some(left)
                && methods_of(&left)?.contains(o)
            {
                fp.members_removed.push((relation_name(&left)?, *o));
                batch.leave.push((left, *o));
            }
            let Some(rel) = head else {
                continue;
            };
            if !self.takes_rules(&rel, items, &nominal_of)? {
                continue;
            }
            let id = records[k].id;
            let name = relation_name(&rel)?;
            let methods = methods_of(&rel)?;
            if !methods.contains(&id) {
                fp.members_added.push((name.clone(), id));
                batch.join.push((rel, id));
            }
            if let Some((_, o, _)) = fp.names_retargeted.iter().find(|(q, _, _)| *q == p)
                && methods.contains(o)
            {
                fp.members_removed.push((name, *o));
                batch.leave.push((rel, *o));
            }
        }
        // A rule whose last name the text drops leaves its relation.
        for (_, gone) in &fp.names_removed {
            if records.iter().any(|r| r.id == *gone) {
                continue;
            }
            let Some(rel) = self.rule_relation(gone)? else {
                continue;
            };
            let kept = self
                .store
                .read(|tx| tx.names_of(gone))?
                .iter()
                .any(|n| !batch.removes.contains(&n.path));
            if !kept && methods_of(&rel)?.contains(gone) {
                fp.members_removed.push((relation_name(&rel)?, *gone));
                batch.leave.push((rel, *gone));
            }
        }
        fp.members_added.sort();
        fp.members_added.dedup();
        fp.members_removed.sort();
        fp.members_removed.dedup();

        let mut new_records = 0;
        for r in &records {
            if self.store.record(&r.id)?.is_none() {
                new_records += 1;
            }
        }
        batch.records = records.clone();
        batch.comments = comment_sets(
            self,
            ns,
            items,
            &nominal_of,
            &def_index,
            &sigs,
            &records,
            comments,
        )?;
        let changes = methods::memberships(
            self,
            ns,
            items,
            &nominal_of,
            &def_index,
            &sigs,
            &records,
            &provisional,
            &old.keys().cloned().collect(),
        )?;
        batch.built_ins = changes.built_ins;
        for (generic, method, name) in changes.join {
            fp.members_added.push((name, method));
            batch.join.push((generic, method));
        }
        for (generic, method, name) in changes.leave {
            fp.members_removed.push((name, method));
            batch.leave.push((generic, method));
        }
        Ok(FileReport {
            files: 1,
            new_records,
            names_added: fp.names_added.len(),
            names_moved: fp.names_retargeted.len(),
            names_removed: fp.names_removed.len(),
            members_added: fp.members_added.len(),
            members_removed: fp.members_removed.len(),
            ..FileReport::default()
        })
    }
}
