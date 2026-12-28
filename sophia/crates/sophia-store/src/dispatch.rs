//! Multiple dispatch over a store's method tables: which methods a call can
//! reach, what a call's resolution was in a world, and whether a later change
//! of the table can have altered it (SP-006, SR-85). See `dispatch.md`.

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap};

use sophia_hash::canonical::{Reader, Writer};
use sophia_hash::{Digest, NominalId};

use crate::backend::{Backend, ReadTx, Result};
use crate::error::StoreError;
use crate::logic::{Store, now};
use crate::types::{Fact, Input};

use sophialang_core::methods::Declared;
pub use sophialang_core::methods::{Lattice, Ty, TypeError, may_change, reaches};

/// A type the signatures name: whether it is abstract and its supertypes up
/// to `Any`. Without these the lattice assumes two names may overlap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub name: String,
    pub abstract_: bool,
    pub supers: Vec<String>,
    /// For a sophialang type, the type it is directly within; `Any` when it
    /// has no parent.
    pub parent: Option<Ty>,
}

/// The signature of a method or of a call: a tuple type, and what is known of
/// the types in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub ty: Ty,
    pub types: Vec<TypeDecl>,
}

impl Signature {
    /// A signature of sophialang and what is known of its types.
    pub fn declared<'a>(ty: Ty, types: impl Iterator<Item = (&'a str, &'a Declared)>) -> Self {
        let mut types: Vec<TypeDecl> = types
            .map(|(name, d)| TypeDecl {
                name: name.into(),
                abstract_: d.abstract_,
                supers: Vec::new(),
                parent: match (&d.parent, d.abstract_) {
                    (Some(p), _) => Some(p.clone()),
                    (None, true) => Some(Ty::Any),
                    (None, false) => None,
                },
            })
            .collect();
        types.sort_by(|a, b| a.name.cmp(&b.name));
        Signature { ty, types }
    }
}

/// One call to resolve: `caller` calls `generic` with arguments of `sig`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub caller: Digest,
    pub generic: NominalId,
    pub sig: Signature,
    /// `invoke(f, T, …)`: one method chosen for `T` itself.
    pub invoke: bool,
}

/// What a call reaches in a world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// No method applies: the call would fail.
    NoMethod,
    /// One method, whatever the arguments are.
    One(Digest),
    /// The signature is exact and two or more methods apply, none more
    /// specific than the others: Julia's method ambiguity.
    Ambiguous,
    /// The argument types are not exact: which method runs is decided when
    /// it runs.
    Several,
}

/// A recorded dispatch, as read from its fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub call: Call,
    /// The world it was resolved in (SPEC-006 §2).
    pub world: Digest,
    pub reached: Vec<Digest>,
}

impl Dispatch {
    pub fn resolution(&self) -> Resolution {
        match self.reached.as_slice() {
            [] => Resolution::NoMethod,
            [m] => Resolution::One(*m),
            _ if self.call.sig.ty.ground() => Resolution::Ambiguous,
            _ => Resolution::Several,
        }
    }
}

/// The fact kind of a method's signature: subject the method.
pub const SIGNATURE: &str = "method-signature";
/// The fact kind of a call's resolution: subject the caller.
pub const DISPATCH: &str = "dispatch";
const BY: (&str, &str) = ("sophia-dispatch", "1");

fn lattice<'a>(sigs: impl IntoIterator<Item = &'a Signature>) -> Lattice {
    let mut l = Lattice::default();
    for d in sigs.into_iter().flat_map(|s| &s.types) {
        l.insert(&d.name, d.abstract_, d.supers.clone());
        if let Some(p) = &d.parent {
            let parent = (*p != Ty::Any).then(|| p.clone());
            l.declare(&d.name, d.abstract_, parent);
        }
    }
    l
}

fn write_signature(w: &mut Writer, s: &Signature) {
    let o = w.open("sig");
    for t in s.ty.tokens() {
        w.str("t", &t);
    }
    w.close(o);
    for d in &s.types {
        let o = w.open("type");
        w.str("name", &d.name);
        w.u64("abstract", u64::from(d.abstract_));
        for sup in &d.supers {
            w.str("super", sup);
        }
        if let Some(p) = &d.parent {
            let o = w.open("parent");
            p.tokens().iter().for_each(|t| w.str("t", t));
            w.close(o);
        }
        w.close(o);
    }
}

fn read_signature(r: &mut Reader<'_>) -> Option<Signature> {
    let read_type = |mut r: Reader<'_>| {
        let mut tokens = Vec::new();
        while !r.is_empty() {
            tokens.push(r.expect_str("t").ok()?);
        }
        Ty::from_tokens(&tokens).ok()
    };
    let ty = read_type(r.enter("sig").ok()?)?;
    let mut types = Vec::new();
    while !r.is_empty() {
        let mut d = r.enter("type").ok()?;
        let name = d.expect_str("name").ok()?.to_string();
        let abstract_ = d.expect("abstract").ok()? != 0u64.to_le_bytes();
        let mut supers = Vec::new();
        while !d.is_empty() && d.peek_tag().ok()? == "super" {
            supers.push(d.expect_str("super").ok()?.to_string());
        }
        let parent = match d.is_empty() {
            true => None,
            false => Some(read_type(d.enter("parent").ok()?)?),
        };
        types.push(TypeDecl {
            name,
            abstract_,
            supers,
            parent,
        });
    }
    Some(Signature { ty, types })
}

fn digest(r: &mut Reader<'_>, tag: &str) -> Option<Digest> {
    Digest::from_slice(r.expect(tag).ok()?)
}

/// The dispatch a fact records; `None` for another kind of fact and for
/// bytes that do not read.
pub fn decode_dispatch(f: &Fact) -> Option<Dispatch> {
    if f.kind != DISPATCH {
        return None;
    }
    let mut r = Reader::new(&f.value);
    let generic = digest(&mut r, "generic")?;
    let world = digest(&mut r, "world")?;
    let invoke = r.expect("invoke").ok()? != 0u64.to_le_bytes();
    let mut list = r.enter("reached").ok()?;
    let mut reached = Vec::new();
    while !list.is_empty() {
        reached.push(digest(&mut list, "m")?);
    }
    let sig = read_signature(&mut r)?;
    Some(Dispatch {
        call: Call {
            caller: f.subject,
            generic,
            sig,
            invoke,
        },
        world,
        reached,
    })
}

/// The nominal types among these, at their versions now: a struct or an
/// abstract type can get another parent.
fn types_in<T: ReadTx + ?Sized>(tx: &T, s: &Signature) -> Result<Vec<Input>> {
    let mut out = Vec::new();
    for d in s.types.iter().filter_map(|d| d.name.parse().ok()) {
        if let Some(n) = tx.nominal(&d)? {
            out.push(Input::Relation {
                nominal: d,
                version: n.version,
            });
        }
    }
    Ok(out)
}

/// The signature recorded for a method, if any. One whose types have changed
/// since is none.
fn signature_in<T: ReadTx + ?Sized>(tx: &T, method: &Digest) -> Result<Option<Signature>> {
    let facts = tx.facts_of(method)?;
    let newest = facts
        .iter()
        .filter(|f| f.kind == SIGNATURE)
        .max_by_key(|f| (f.derived_at, f.id));
    let Some(f) = newest else { return Ok(None) };
    let Some(s) = read_signature(&mut Reader::new(&f.value)) else {
        return Ok(None);
    };
    let holds = types_in(tx, &s)?.iter().all(|i| f.inputs.contains(i));
    Ok(holds.then_some(s))
}

/// Whether the table of `d`'s generic function has changed since its world in
/// a way that can alter what its call reaches: a method it reached is gone, or
/// a new one [`may_change`] it. `current` are the function's methods now.
/// Also when one of the call's types may have got another parent.
fn stale_in<T: ReadTx + ?Sized>(tx: &T, f: &Fact, d: &Dispatch, then: &[Digest]) -> Result<bool> {
    let types = types_in(tx, &d.call.sig)?;
    if !types.iter().all(|i| f.inputs.contains(i)) {
        return Ok(true);
    }
    let current: BTreeSet<Digest> = tx
        .relation(&d.call.generic)?
        .into_iter()
        .map(|e| e.member)
        .collect();
    let then: BTreeSet<Digest> = then.iter().copied().collect();
    if d.reached.iter().any(|m| !current.contains(m)) {
        return Ok(true);
    }
    let added: Vec<Digest> = current.difference(&then).copied().collect();
    if added.is_empty() {
        return Ok(false);
    }
    let mut reached = Vec::new();
    for m in &d.reached {
        reached.extend(signature_in(tx, m)?);
    }
    for m in added {
        let Some(new) = signature_in(tx, &m)? else {
            return Ok(true);
        };
        let l = lattice(reached.iter().chain([&d.call.sig, &new]));
        let tys: Vec<&Ty> = reached.iter().map(|s| &s.ty).collect();
        if may_change(&l, &d.call.sig.ty, d.call.invoke, &tys, &new.ty) {
            return Ok(true);
        }
    }
    Ok(false)
}

impl<B: Backend> Store<B> {
    /// Records methods\' signatures, which a front end read from their
    /// source or asked the language for.
    pub fn record_signatures(&self, signatures: &[(Digest, Signature)]) -> Result<u64> {
        let at = now();
        let facts = self.backend().read(|tx| {
            let fact = |(method, s): &(Digest, Signature)| {
                let mut w = Writer::new();
                write_signature(&mut w, s);
                let mut inputs = vec![Input::Content(*method)];
                inputs.extend(types_in(tx, s)?);
                Ok(Fact::new(SIGNATURE, *method, w.finish(), BY, inputs, at))
            };
            signatures.iter().map(fact).collect::<Result<Vec<Fact>>>()
        })?;
        self.record_facts(&facts)
    }

    /// Whether a dispatch fact may no longer hold: a method it reached is
    /// gone, or a method added since its world [`may_change`] it. A fact that
    /// does not read, or whose world the store does not hold, is stale.
    pub(crate) fn is_dispatch_stale(&self, f: &Fact) -> Result<bool> {
        let Some(d) = decode_dispatch(f) else {
            return Ok(true);
        };
        let then = match self.world_members(&d.world, &d.call.generic) {
            Ok(m) => m,
            Err(StoreError::NotFound(_)) => return Ok(true),
            Err(e) => return Err(e),
        };
        self.backend().read(|tx| stale_in(tx, f, &d, &then))
    }

    pub fn signature(&self, method: &Digest) -> Result<Option<Signature>> {
        self.backend().read(|tx| signature_in(tx, method))
    }

    /// Resolves each call in the current world and records it as a fact.
    /// Returns the world and the facts, in the order of `calls`.
    pub fn record_dispatch(&self, calls: &[Call]) -> Result<(Digest, Vec<Fact>)> {
        let world = self.snapshot_world()?;
        Ok((world, self.record_dispatch_in(&world, calls)?))
    }

    /// Resolves each call in a world that was snapshot before, and records it
    /// as a fact. Returns the facts, in the order of `calls`.
    pub fn record_dispatch_in(&self, world: &Digest, calls: &[Call]) -> Result<Vec<Fact>> {
        let at = now();
        type Table = Vec<(Digest, Option<Signature>)>;
        let mut tables: HashMap<NominalId, (u64, Table)> = HashMap::new();
        let mut facts = Vec::new();
        for call in calls {
            if let Entry::Vacant(slot) = tables.entry(call.generic) {
                let members = self.world_members(world, &call.generic)?;
                let table = self.backend().read(|tx| {
                    let version = tx
                        .nominal(&call.generic)?
                        .ok_or_else(|| StoreError::NotFound(call.generic.to_hex()))?
                        .version;
                    let table = members
                        .iter()
                        .map(|m| Ok((*m, signature_in(tx, m)?)))
                        .collect::<Result<Table>>()?;
                    Ok((version, table))
                })?;
                slot.insert(table);
            }
            let (version, table) = &tables[&call.generic];
            let l = lattice(
                table
                    .iter()
                    .filter_map(|(_, s)| s.as_ref())
                    .chain([&call.sig]),
            );
            let methods: Vec<(Digest, Option<&Ty>)> = table
                .iter()
                .map(|(m, s)| (*m, s.as_ref().map(|s| &s.ty)))
                .collect();
            let reached = reaches(&l, &call.sig.ty, call.invoke, &methods);
            let mut w = Writer::new();
            w.field("generic", call.generic.as_bytes());
            w.field("world", world.as_bytes());
            w.u64("invoke", u64::from(call.invoke));
            let o = w.open("reached");
            for m in &reached {
                w.field("m", m.as_bytes());
            }
            w.close(o);
            write_signature(&mut w, &call.sig);
            let mut inputs = vec![Input::Relation {
                nominal: call.generic,
                version: *version,
            }];
            inputs.extend(self.backend().read(|tx| types_in(tx, &call.sig))?);
            facts.push(Fact::new(DISPATCH, call.caller, w.finish(), BY, inputs, at));
        }
        self.record_facts(&facts)?;
        Ok(facts)
    }
}
