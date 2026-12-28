//! Definitions by id, for what runs or checks them. See `load.md`.

use std::collections::HashMap;

use sophia_hash::{Digest, NominalId, Record};

use crate::{Definition, definition_of};

/// Where definitions come from.
pub trait Definitions {
    /// The definition, and the ids of its recursive group's members in their
    /// canonical order (only itself when it is not recursive with others).
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)>;

    /// The definition that declares a nominal entity, when it is known: a
    /// struct's `layout`, an `abstract` record, a relation's signature. It joins it as a member.
    fn declaration(&self, _: &NominalId) -> Option<Digest> {
        None
    }

    /// A full name of a nominal entity or a definition, for messages.
    fn name(&self, _: &NominalId) -> Option<String> {
        None
    }
}

/// What [`Definitions::load`] gives for a record and its whole component, in
/// any order. `None` when the component is not whole or does not decode.
pub fn load_record(record: &Record, component: &[Record]) -> Option<(Definition, Vec<Digest>)> {
    let mut group: Vec<(u32, Digest)> = component.iter().map(|r| (r.index, r.id)).collect();
    group.sort();
    whole(record, &group)
}

fn whole(record: &Record, group: &[(u32, Digest)]) -> Option<(Definition, Vec<Digest>)> {
    let whole = group.len() == record.component_size as usize
        && group.iter().enumerate().all(|(i, m)| m.0 as usize == i);
    if !whole {
        return None;
    }
    let ids = group.iter().map(|m| m.1).collect();
    Some((definition_of(record).ok()?, ids))
}

/// Definitions held in memory.
#[derive(Debug, Default)]
pub struct Records {
    by_id: HashMap<Digest, Record>,
    groups: HashMap<Digest, Vec<(u32, Digest)>>,
    declarations: HashMap<NominalId, Digest>,
    names: HashMap<NominalId, String>,
}

impl Records {
    pub fn new<'a>(records: impl IntoIterator<Item = &'a Record>) -> Records {
        let mut out = Records::default();
        for r in records {
            if out.by_id.insert(r.id, r.clone()).is_none() {
                let g = out.groups.entry(r.component).or_default();
                g.push((r.index, r.id));
            }
        }
        for g in out.groups.values_mut() {
            g.sort();
        }
        out
    }

    /// With what declares these nominal entities.
    pub fn with_declarations(self, declarations: HashMap<NominalId, Digest>) -> Records {
        Records {
            declarations,
            ..self
        }
    }

    /// With names of nominal entities and definitions.
    pub fn with_names(self, names: HashMap<NominalId, String>) -> Records {
        Records { names, ..self }
    }
}

impl Definitions for Records {
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)> {
        let r = self.by_id.get(id)?;
        whole(r, self.groups.get(&r.component)?)
    }

    fn declaration(&self, id: &NominalId) -> Option<Digest> {
        self.declarations.get(id).copied()
    }

    fn name(&self, id: &NominalId) -> Option<String> {
        self.names.get(id).cloned()
    }
}
