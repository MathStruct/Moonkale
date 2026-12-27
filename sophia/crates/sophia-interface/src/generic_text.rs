//! The methods a text gives generic functions, and what saving them changes
//! in their relations (B-123). See `generic_text.md`.

use std::collections::{BTreeMap, BTreeSet};

use sophia_hash::{Digest, Record};
use sophia_store::{Backend, StoreError};
use sophialang_core::{Definition, NominalKind, Term, definition_of};
use sophialang_syntax::{Item, signature};

use crate::{Interface, last_segment};

/// A method that joins or leaves a generic function: the entity, the
/// method's record, and the entity's name.
pub(crate) type Change = (Digest, Digest, String);

#[derive(Debug, Default)]
pub(crate) struct Memberships {
    pub join: Vec<Change>,
    pub leave: Vec<Change>,
}

#[derive(Debug)]
pub(crate) enum MethodError {
    Store(StoreError),
    /// What the text asks for cannot be.
    Text(String),
}

impl From<StoreError> for MethodError {
    fn from(e: StoreError) -> Self {
        MethodError::Store(e)
    }
}

/// The generic function a method item is of: its entity and its full name.
/// `nominal_of` holds the entities of the text's own items.
pub(crate) fn generic_of<B: Backend + Sync>(
    i: &Interface<B>,
    ns: &str,
    items: &[Item],
    nominal_of: &BTreeMap<usize, Digest>,
    generic: &Term,
) -> Result<(Digest, String), MethodError> {
    match generic {
        Term::Draft(j) => {
            let j = *j as usize;
            Ok((nominal_of[&j], crate::edit::abs(ns, items[j].name())))
        }
        Term::Nominal(id) => {
            let names = i.store().read(|tx| tx.names_of(id))?;
            let name = names.into_iter().map(|n| n.path).min();
            let kind = i.store().nominal(id)?.map(|n| n.kind);
            match name {
                Some(n) if kind.as_deref() == Some(NominalKind::Generic.as_str()) => Ok((*id, n)),
                Some(n) => Err(MethodError::Text(format!(
                    "`{}` is not a generic function",
                    last_segment(&n)
                ))),
                None => Err(MethodError::Text(
                    "this generic function has no name".into(),
                )),
            }
        }
        _ => Err(MethodError::Text(
            "a method needs a generic function".into(),
        )),
    }
}

/// What saving `items` changes in the relations of generic functions.
/// `records[k]` is the record of item `def_index[k]`. A generic function the
/// text declares ends up with exactly the text's methods; one the text only
/// adds to keeps the others, and loses a method only to one with the same
/// parameter types. `provisional` entities are not in the store yet.
#[allow(clippy::too_many_arguments)]
pub(crate) fn memberships<B: Backend + Sync>(
    i: &Interface<B>,
    ns: &str,
    items: &[Item],
    nominal_of: &BTreeMap<usize, Digest>,
    def_index: &[usize],
    records: &[Record],
    provisional: &BTreeSet<Digest>,
) -> Result<Memberships, MethodError> {
    // Per generic function: its name, whether the text declares it, and the
    // text's methods.
    let mut generics: BTreeMap<Digest, (String, bool, Vec<&Record>)> = BTreeMap::new();
    for (j, item) in items.iter().enumerate() {
        if item.nominal_kind() == Some(NominalKind::Generic) {
            let name = crate::edit::abs(ns, item.name());
            generics.insert(nominal_of[&j], (name, true, Vec::new()));
        }
    }
    for (k, &j) in def_index.iter().enumerate() {
        let Some(generic) = items[j].method_of() else {
            continue;
        };
        let (id, name) = generic_of(i, ns, items, nominal_of, generic)?;
        let entry = generics.entry(id).or_insert((name, false, Vec::new()));
        entry.2.push(&records[k]);
    }

    let decode = |r: &Record| -> Result<Definition, MethodError> {
        definition_of(r).map_err(|e| MethodError::Store(StoreError::Codec(e.to_string())))
    };
    let mut out = Memberships::default();
    for (id, (name, declared, methods)) in generics {
        let mut types: Vec<Vec<Term>> = Vec::new();
        for m in &methods {
            let def = decode(m)?;
            let these: Vec<Term> = signature(&def).into_iter().cloned().collect();
            if types.contains(&these) {
                return Err(MethodError::Text(format!(
                    "`{}` is given two methods with the same parameter types",
                    last_segment(&name)
                )));
            }
            types.push(these);
        }
        let now = if provisional.contains(&id) {
            Vec::new()
        } else {
            i.store().methods(&id)?
        };
        let ours: BTreeSet<Digest> = methods.iter().map(|m| m.id).collect();
        for old in &now {
            if ours.contains(old) {
                continue;
            }
            let replaced = declared || {
                let record = i
                    .store()
                    .record(old)?
                    .ok_or_else(|| StoreError::NotFound(old.to_hex()))?;
                let def = decode(&record)?;
                let these: Vec<Term> = signature(&def).into_iter().cloned().collect();
                types.contains(&these)
            };
            if replaced {
                out.leave.push((id, *old, name.clone()));
            }
        }
        for m in ours {
            if !now.contains(&m) {
                out.join.push((id, m, name.clone()));
            }
        }
    }
    Ok(out)
}
