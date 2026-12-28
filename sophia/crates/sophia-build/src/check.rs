//! The mandatory checks (SPEC-003 §7) over a store that exists. See
//! `sophia_build.md`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use sophia_hash::{Digest, NominalId};
use sophia_store::{Backend, ReadTx, Store, StoreError};
use sophialang_core::{Checker, Definition, Definitions, Kind, LANG, load_record};

/// A stored definition that breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IllFormed {
    pub id: Digest,
    /// Its names, sorted. It may have none.
    pub names: Vec<String>,
    pub faults: Vec<String>,
}

/// A store's definitions. An error of the store is kept for the caller.
pub(crate) struct Stored<'t> {
    tx: &'t dyn ReadTx,
    /// The members of the nominal entities, when it is not the current ones.
    world: Option<&'t BTreeMap<NominalId, Vec<Digest>>>,
    error: RefCell<Option<StoreError>>,
}

impl<'t> Stored<'t> {
    pub(crate) fn new(tx: &'t dyn ReadTx) -> Self {
        Stored {
            tx,
            world: None,
            error: RefCell::new(None),
        }
    }

    /// With the members that a world has.
    pub(crate) fn in_world(
        tx: &'t dyn ReadTx,
        world: &'t BTreeMap<NominalId, Vec<Digest>>,
    ) -> Self {
        Stored {
            world: Some(world),
            ..Stored::new(tx)
        }
    }

    /// The first error since the last call.
    pub(crate) fn result(&self) -> Result<(), StoreError> {
        self.error.take().map_or(Ok(()), Err)
    }

    fn read(&self, id: &Digest) -> Result<Option<(Definition, Vec<Digest>)>, StoreError> {
        let Some(r) = self.tx.record(id)?.filter(|r| r.lang == LANG) else {
            return Ok(None);
        };
        if r.component_size == 1 {
            return Ok(load_record(&r, std::slice::from_ref(&r)));
        }
        Ok(load_record(&r, &self.tx.component(&r.component)?))
    }

    /// The one member that declares it.
    fn read_declaration(&self, id: &NominalId) -> Result<Option<Digest>, StoreError> {
        let kinds = [Kind::Layout, Kind::Abstract, Kind::Relation].map(Kind::as_str);
        let mut found = Vec::new();
        let members = match self.world {
            Some(w) => w.get(id).cloned().unwrap_or_default(),
            None => {
                let now = self.tx.relation(id)?;
                now.into_iter().map(|m| m.member).collect()
            }
        };
        for m in members {
            let record = self.tx.record(&m)?;
            if record.is_some_and(|r| kinds.contains(&r.kind.as_str())) {
                found.push(m);
            }
        }
        Ok(match found[..] {
            [one] => Some(one),
            _ => None,
        })
    }
}

impl Definitions for Stored<'_> {
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)> {
        self.read(id).unwrap_or_else(|e| {
            self.error.borrow_mut().get_or_insert(e);
            None
        })
    }

    fn declaration(&self, id: &NominalId) -> Option<Digest> {
        self.read_declaration(id).unwrap_or_else(|e| {
            self.error.borrow_mut().get_or_insert(e);
            None
        })
    }

    fn name(&self, id: &NominalId) -> Option<String> {
        let names = self.tx.names_of(id).unwrap_or_else(|e| {
            self.error.borrow_mut().get_or_insert(e);
            Vec::new()
        });
        names.into_iter().map(|n| n.path).min()
    }
}

/// Every sophialang definition of the store that breaks a rule, by id. It
/// changes nothing, and such a definition stays readable.
pub fn check_store<B: Backend>(store: &Store<B>) -> Result<Vec<IllFormed>, StoreError> {
    store.read(|tx| {
        let mut names: HashMap<Digest, Vec<String>> = HashMap::new();
        for n in tx.names_under("", usize::MAX)? {
            names.entry(n.target.digest()).or_default().push(n.path);
        }
        names.values_mut().for_each(|n| n.sort());
        let mut ids = tx.records_of_kind(None, usize::MAX)?;
        ids.sort();
        let defs = Stored::new(tx);
        let mut checker = Checker::new(&defs);
        let mut out = Vec::new();
        for id in ids {
            if tx.record(&id)?.is_none_or(|r| r.lang != LANG) {
                continue;
            }
            let faults = checker.check(&id);
            defs.result()?;
            if faults.is_empty() {
                continue;
            }
            let name_of = |d: &Digest| {
                let first = names.get(d).and_then(|n| n.first());
                first.cloned().unwrap_or_else(|| d.short(12))
            };
            out.push(IllFormed {
                id,
                names: names.get(&id).cloned().unwrap_or_default(),
                faults: faults.iter().map(|f| f.message(&name_of)).collect(),
            });
        }
        Ok(out)
    })
}
