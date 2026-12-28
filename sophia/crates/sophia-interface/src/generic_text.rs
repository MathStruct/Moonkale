//! The methods a text gives generic functions, and what saving them changes
//! in their relations (B-123). See `generic_text.md`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use sophia_hash::{Digest, NominalId, Record};
use sophia_store::{Backend, ReadTx, StoreError};
use sophialang_core::builtin_methods::{self, FUNCTIONS, OPERATORS, extensible};
use sophialang_core::load::{Definitions, Records, load_record};
use sophialang_core::methods::{Fault, MethodType, method_type, table_faults, unseen_message};
use sophialang_core::samples::builtin;
use sophialang_core::{Definition, Kind, NominalKind, Term, definition_of};
use sophialang_syntax::{Item, signature};

use crate::{Interface, last_segment};

/// A method that joins or leaves a generic function: the entity, the
/// method's record, and the entity's name.
pub(crate) type Change = (Digest, Digest, String);

#[derive(Debug, Default)]
pub(crate) struct Memberships {
    pub join: Vec<Change>,
    pub leave: Vec<Change>,
    /// The built-ins that `join` adds to, which the store may not have yet.
    pub built_ins: Vec<(Digest, String, String, String)>,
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
        Term::Nominal(id) if extensible(id).is_some() => {
            let name = extensible(id).expect("guarded");
            Ok((*id, name.into()))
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
    sigs: &[(usize, Definition)],
    records: &[Record],
    provisional: &BTreeSet<Digest>,
    covered: &BTreeSet<String>,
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
    // The text's own records, and the layouts it declares its structs with:
    // a method may take a type the same text defines.
    // The records of `sigs` come after those of `def_index`.
    let layouts = sigs
        .iter()
        .zip(&records[def_index.len()..])
        .filter(|((_, d), _)| matches!(d.kind, Kind::Layout | Kind::Abstract))
        .map(|((j, _), r)| (nominal_of[j], r.id));
    let new = Records::new(records).with_declarations(layouts.collect());
    // The names of the text's own definitions, for the message of a fault.
    let named: BTreeMap<Digest, String> = def_index
        .iter()
        .zip(records)
        .map(|(j, r)| (r.id, crate::edit::abs(ns, items[*j].name())))
        .collect();
    // A built-in's methods are in the text of the type they belong with:
    // one that speaks for that type says which of them there are.
    let owned = owned_types(i, ns, items, nominal_of, def_index, records, covered)?;
    for (method, home) in built_in_table(i, &new)? {
        let (builtin, name, _) = method;
        if home.is_some_and(|h| owned.contains(&h)) {
            generics
                .entry(builtin)
                .or_insert((name.into(), false, Vec::new()));
        }
    }
    let mut out = Memberships::default();
    for (id, (name, declared, methods)) in generics {
        let built_in = extensible(&id);
        if built_in.is_some() {
            for m in &methods {
                let def = decode(m)?;
                let ty = typed(i, &new, &def, m.id)?;
                if ty.unseen.is_none()
                    && let Some(why) = builtin_methods::refusal(&id, &ty)
                {
                    return Err(MethodError::Text(why));
                }
                if let Some(home) = builtin_methods::home_type(&ty) {
                    for n in i.store().read(|tx| tx.names_of(&home))? {
                        if let Some((path, token)) = i.store().laid_out(&n.path)? {
                            let e = StoreError::LaidOut { path, token };
                            return Err(MethodError::Store(e));
                        }
                    }
                }
            }
        }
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
                    || (built_in.is_some()
                        && builtin_methods::home_type(&typed(i, &new, &def, *old)?)
                            .is_some_and(|h| owned.contains(&h)))
            };
            if replaced {
                out.leave.push((id, *old, name.clone()));
            }
        }
        let kept = now
            .iter()
            .filter(|m| !ours.contains(m) && !out.leave.iter().any(|(g, l, _)| (g, l) == (&id, m)));
        let after: Vec<Digest> = kept.chain(&ours).copied().collect();
        if let Some(why) = fault(i, &new, &after, &named)? {
            return Err(MethodError::Text(format!(
                "`{}`: {why}",
                last_segment(&name)
            )));
        }
        for m in ours {
            if !now.contains(&m) {
                if built_in.is_some() {
                    let kind = "generic".into();
                    let lang = sophialang_core::LANG.into();
                    out.built_ins.push((id, lang, kind, name.clone()));
                }
                out.join.push((id, m, name.clone()));
            }
        }
    }
    Ok(out)
}

/// What the stored method `def` (record `id`) takes, with the save's new
/// definitions.
fn typed<B: Backend + Sync>(
    i: &Interface<B>,
    new: &Records,
    def: &Definition,
    id: Digest,
) -> Result<MethodType, StoreError> {
    i.store().read(|tx| {
        let defs = Pending::new(tx, new);
        let group = defs.load(&id).map(|(_, g)| g).unwrap_or_else(|| vec![id]);
        let ty = method_type(&defs, def, &group);
        defs.finish(ty)
    })
}

/// The types of the tree whose built-in methods a text speaks for. It speaks
/// for a type under the type's smallest name alone, which is where its text
/// has the methods: the type each of its names had, and the one it gives now.
fn owned_types<B: Backend + Sync>(
    i: &Interface<B>,
    ns: &str,
    items: &[Item],
    nominal_of: &BTreeMap<usize, Digest>,
    def_index: &[usize],
    records: &[Record],
    covered: &BTreeSet<String>,
) -> Result<BTreeSet<Digest>, StoreError> {
    // Each type the text declares, by its full name.
    let mut now: BTreeMap<String, Digest> = BTreeMap::new();
    for (&j, id) in nominal_of {
        if matches!(
            items[j].nominal_kind(),
            Some(NominalKind::Struct | NominalKind::Abstract)
        ) {
            now.insert(crate::edit::abs(ns, items[j].name()), *id);
        }
    }
    for (&j, r) in def_index.iter().zip(records) {
        if items[j].definition().kind == Kind::Data {
            now.insert(crate::edit::abs(ns, items[j].name()), r.id);
        }
    }
    let mut spoken: BTreeSet<String> = covered.clone();
    spoken.extend(now.keys().cloned());
    i.store().read(|tx| {
        let mut ids: BTreeSet<Digest> = now.values().copied().collect();
        for path in &spoken {
            if let Some(n) = tx.name(path)? {
                ids.insert(n.target.digest());
            }
        }
        let mut owned = BTreeSet::new();
        for id in ids {
            let names: BTreeSet<String> = tx.names_of(&id)?.into_iter().map(|n| n.path).collect();
            let declared = now.iter().filter(|(_, t)| **t == id).map(|(p, _)| p);
            // One the text no longer declares stays while another text has
            // a name of it.
            let kept = !now.values().any(|t| *t == id) && !names.is_subset(&spoken);
            let smallest = names.iter().chain(declared).min();
            if !kept && smallest.is_some_and(|p| spoken.contains(p)) {
                owned.insert(id);
            }
        }
        Ok(owned)
    })
}

/// A method of a built-in: the built-in, its name and the method's record.
pub(crate) type BuiltInMethod = (Digest, &'static str, Digest);

/// Every method of a built-in, with the type of the tree it belongs with.
fn built_in_table_in<T: ReadTx + ?Sized>(
    tx: &T,
    new: &Records,
) -> Result<Vec<(BuiltInMethod, Option<Digest>)>, StoreError> {
    let defs = Pending::new(tx, new);
    let mut out = Vec::new();
    for name in OPERATORS.into_iter().chain(FUNCTIONS) {
        let id = builtin(name);
        for e in tx.relation(&id)? {
            if e.removed_seq.is_some() {
                continue;
            }
            let home = defs.load(&e.member).and_then(|(def, group)| {
                builtin_methods::home_type(&method_type(&defs, &def, &group))
            });
            out.push(((id, name, e.member), home));
        }
    }
    defs.finish(out)
}

fn built_in_table<B: Backend + Sync>(
    i: &Interface<B>,
    new: &Records,
) -> Result<Vec<(BuiltInMethod, Option<Digest>)>, StoreError> {
    i.store().read(|tx| built_in_table_in(tx, new))
}

/// The methods of built-ins that the text of the name `path` has, when that
/// name is for the type `ty`: none unless it is the type's smallest.
pub(crate) fn built_in_methods_in<T: ReadTx + ?Sized>(
    tx: &T,
    ty: &Digest,
    path: &str,
) -> Result<Vec<BuiltInMethod>, StoreError> {
    let smallest = tx.names_of(ty)?.into_iter().map(|n| n.path).min();
    if smallest.as_deref() != Some(path) {
        return Ok(Vec::new());
    }
    let table = built_in_table_in(tx, &Records::default())?;
    Ok(table
        .into_iter()
        .filter(|(_, home)| *home == Some(*ty))
        .map(|(m, _)| m)
        .collect())
}

/// What `sophia build` would refuse in a generic function with `methods`.
fn fault<B: Backend + Sync>(
    i: &Interface<B>,
    new: &Records,
    methods: &[Digest],
    named: &BTreeMap<Digest, String>,
) -> Result<Option<String>, StoreError> {
    i.store().read(|tx| {
        let defs = Pending::new(tx, new);
        let types: Vec<_> = methods
            .iter()
            .filter_map(|id| defs.load(id))
            .map(|(def, group)| method_type(&defs, &def, &group))
            .collect();
        defs.finish(())?;
        let why = match table_faults(&defs, &types).into_iter().next() {
            None => return Ok(None),
            Some(Fault::Unseen(_, u)) => {
                let name = match u.erased_by {
                    Some(t) => match named.get(&t) {
                        Some(n) => Some(n.clone()),
                        None => tx.names_of(&t)?.into_iter().map(|n| n.path).min(),
                    },
                    None => None,
                };
                let why = unseen_message(&u, name.as_deref());
                format!("a call could not choose one of its methods: {why}")
            }
            Some(Fault::Ambiguous(..)) => {
                "some calls would fit two of its methods, and neither is more specific".into()
            }
        };
        Ok(Some(why))
    })
}

/// The store's definitions, and those a save is about to write.
struct Pending<'a, T: ?Sized> {
    tx: &'a T,
    new: &'a Records,
    /// The first failure to read, which is not the same as "not there".
    error: RefCell<Option<StoreError>>,
}

impl<'a, T: ReadTx + ?Sized> Pending<'a, T> {
    fn new(tx: &'a T, new: &'a Records) -> Self {
        Pending {
            tx,
            new,
            error: RefCell::new(None),
        }
    }

    /// `value`, unless a read on the way to it failed.
    fn finish<V>(&self, value: V) -> Result<V, StoreError> {
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(value),
        }
    }

    fn stored(&self, id: &Digest) -> Result<Option<(Definition, Vec<Digest>)>, StoreError> {
        let Some(r) = self.tx.record(id)? else {
            return Ok(None);
        };
        Ok(load_record(&r, &self.tx.component(&r.component)?))
    }

    fn layout(&self, id: &NominalId) -> Result<Option<Digest>, StoreError> {
        for m in self.tx.relation(id)? {
            let record = self.tx.record(&m.member)?;
            if record.is_some_and(|r| {
                [Kind::Layout, Kind::Abstract]
                    .map(Kind::as_str)
                    .contains(&r.kind.as_str())
            }) {
                return Ok(Some(m.member));
            }
        }
        Ok(None)
    }

    fn or_keep<V: Default>(&self, read: Result<V, StoreError>) -> V {
        read.unwrap_or_else(|e| {
            self.error.borrow_mut().get_or_insert(e);
            V::default()
        })
    }
}

impl<T: ReadTx + ?Sized> Definitions for Pending<'_, T> {
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)> {
        self.new.load(id).or_else(|| self.or_keep(self.stored(id)))
    }

    fn declaration(&self, id: &NominalId) -> Option<Digest> {
        self.new
            .declaration(id)
            .or_else(|| self.or_keep(self.layout(id)))
    }
}
