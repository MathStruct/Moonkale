//! Several changes in one write transaction: what an editor's save or an
//! accepted proposal does (SPEC-010 §8). See `batch.md`.

use sophia_hash::{Digest, NominalId, Record};

use crate::CommentSet;
use crate::backend::{Backend, Result};
use crate::error::StoreError;
use crate::logic::{Store, UpdateReport, validate_path};
use crate::types::*;

/// The changes of one edit, applied in the order of the fields.
#[derive(Debug, Default)]
pub struct Batch {
    /// Stored first, so that everything below can refer to them.
    pub records: Vec<Record>,
    /// New nominal entities with their names: id, language, kind, path. The
    /// caller draws the id, since records may refer to it.
    pub nominals: Vec<(NominalId, String, String, String)>,
    /// The language's own entities that a membership below needs: id,
    /// language, kind, label. One that exists is left as it is.
    pub built_ins: Vec<(NominalId, String, String, String)>,
    /// Names to remove.
    pub removes: Vec<String>,
    /// Names to move, keeping their target: (from, to).
    pub renames: Vec<(String, String)>,
    /// Names to point at other content: (path, record id, expected version).
    pub moves: Vec<(String, Digest, u64)>,
    /// New names for records.
    pub adds: Vec<(String, Digest, Visibility)>,
    /// Memberships to end: (nominal entity, member). One that is no member
    /// is skipped.
    pub leave: Vec<(NominalId, Digest)>,
    /// Memberships to add. One that is a member already is skipped.
    pub join: Vec<(NominalId, Digest)>,
    /// The comments each name's definition has from now on. A set the
    /// store already reads is not written again.
    pub comments: Vec<CommentSet>,
}

/// What [`Store::apply_batch`] did to the moved names.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct BatchReport {
    /// One report per entry of [`Batch::moves`], in order.
    pub moves: Vec<UpdateReport>,
}

impl<B: Backend> Store<B> {
    /// Applies `batch` if the log is still at `at`, the position its changes
    /// were planned from. Otherwise [`StoreError::LogMoved`]: plan again.
    /// Either every change is written or none is.
    pub fn apply_batch(&self, at: u64, batch: &Batch) -> Result<BatchReport> {
        for (.., p) in &batch.nominals {
            validate_path(p)?;
        }
        for p in batch.renames.iter().map(|(_, to)| to) {
            validate_path(p)?;
        }
        for (p, ..) in &batch.adds {
            validate_path(p)?;
        }
        self.backend().write(|tx| {
            let found = tx.last_seq()?;
            if found != at {
                return Err(StoreError::LogMoved {
                    expected: at,
                    found,
                });
            }
            self.put_new(tx, &batch.records)?;
            self.check_components(tx, &batch.records)?;
            for (id, lang, kind, path) in &batch.nominals {
                self.new_nominal_in(tx, *id, lang, kind, path)?;
            }
            for (id, lang, kind, label) in &batch.built_ins {
                self.ensure_nominal_in(tx, *id, lang, kind, label)?;
            }
            for path in &batch.removes {
                self.remove_in(tx, path, None)?;
            }
            for (from, to) in &batch.renames {
                self.rename_in(tx, from, to, None)?;
            }
            let mut report = BatchReport::default();
            for (path, id, expected) in &batch.moves {
                if !tx.has_record(id)? {
                    return Err(StoreError::NotFound(id.to_hex()));
                }
                // The records are stored and checked above, once.
                report
                    .moves
                    .push(self.update_in(tx, path, &[], *id, *expected)?);
            }
            for (path, id, visibility) in &batch.adds {
                if !tx.has_record(id)? {
                    return Err(StoreError::NotFound(id.to_hex()));
                }
                self.name_new_in(tx, path, Target::Content(*id), *visibility)?;
            }
            for (nominal, member) in &batch.leave {
                if tx.relation(nominal)?.iter().any(|e| e.member == *member) {
                    self.remove_method_in(tx, nominal, member)?;
                }
            }
            for (nominal, member) in &batch.join {
                self.add_method_in(tx, nominal, member)?;
            }
            for set in &batch.comments {
                self.set_comments_in(tx, set)?;
            }
            Ok(report)
        })
    }
}
