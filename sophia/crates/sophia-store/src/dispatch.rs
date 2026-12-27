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

/// A type's encoding that cannot be read.
#[derive(Debug, thiserror::Error)]
#[error("bad type encoding at token {at}: {text}")]
pub struct TypeError {
    pub at: usize,
    pub text: String,
}

/// A method or call signature type. The variants are Julia's, as
/// `dispatch_facts.jl` prints them; sophialang's types are a part of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Any,
    Bottom,
    /// Something the encoder could not express: overlaps everything, a subtype of nothing.
    Unknown,
    /// A named type; `exact` is the full type, `None` when it has free type variables.
    Named {
        name: String,
        exact: Option<String>,
    },
    Union(Vec<Ty>),
    /// `Type{X}`.
    Type(Box<Ty>),
    Vararg(Box<Ty>),
    /// A type variable with this upper bound.
    Var(Box<Ty>),
    Tuple(Vec<Ty>),
}

impl Ty {
    pub fn parse(text: &str) -> std::result::Result<Ty, TypeError> {
        let toks: Vec<&str> = text.split(' ').collect();
        let mut at = 0;
        let ty = parse_tokens(&toks, &mut at).ok_or_else(|| TypeError {
            at,
            text: text.to_owned(),
        })?;
        if at != toks.len() {
            return Err(TypeError {
                at,
                text: text.to_owned(),
            });
        }
        Ok(ty)
    }

    /// The tokens [`Ty::parse`] reads, not joined: a type's spelling may
    /// hold a space.
    fn tokens<'a>(&'a self, out: &mut Vec<std::borrow::Cow<'a, str>>) {
        match self {
            Ty::Any => out.push("any".into()),
            Ty::Bottom => out.push("bot".into()),
            Ty::Unknown => out.push("unk".into()),
            Ty::Named { name, exact } => {
                out.push("n".into());
                out.push(name.as_str().into());
                out.push(exact.as_deref().unwrap_or("~").into());
            }
            Ty::Union(xs) | Ty::Tuple(xs) => {
                out.push(
                    if matches!(self, Ty::Union(_)) {
                        "u"
                    } else {
                        "tup"
                    }
                    .into(),
                );
                out.push(xs.len().to_string().into());
                xs.iter().for_each(|x| x.tokens(out));
            }
            Ty::Type(x) | Ty::Vararg(x) | Ty::Var(x) => {
                out.push(
                    match self {
                        Ty::Type(_) => "t",
                        Ty::Vararg(_) => "v",
                        _ => "tv",
                    }
                    .into(),
                );
                x.tokens(out);
            }
        }
    }

    /// True when the type contains no variable, no unknown and no partly known name,
    /// so that structural equality is type equality.
    fn ground(&self) -> bool {
        match self {
            Ty::Any | Ty::Bottom => true,
            Ty::Unknown | Ty::Var(_) => false,
            Ty::Named { exact, .. } => exact.is_some(),
            Ty::Union(xs) | Ty::Tuple(xs) => xs.iter().all(Ty::ground),
            Ty::Type(x) | Ty::Vararg(x) => x.ground(),
        }
    }
}

/// A named type whose spelling is the only one its type has.
fn canonical(t: &Ty) -> bool {
    match t {
        Ty::Named { exact: Some(e), .. } => {
            !(e.contains("Tuple{") || e.contains("Union{") || e.contains("where"))
        }
        _ => false,
    }
}

/// How deep a type may nest. A stored signature is data from any client.
const MAX_DEPTH: usize = 64;

fn parse_tokens(t: &[&str], at: &mut usize) -> Option<Ty> {
    parse_at(t, at, 0)
}

fn parse_at(t: &[&str], at: &mut usize, depth: usize) -> Option<Ty> {
    if depth > MAX_DEPTH {
        return None;
    }
    let tok = *t.get(*at)?;
    *at += 1;
    let many = |at: &mut usize| -> Option<Vec<Ty>> {
        let k: usize = t.get(*at)?.parse().ok()?;
        *at += 1;
        (0..k).map(|_| parse_at(t, at, depth + 1)).collect()
    };
    Some(match tok {
        "any" => Ty::Any,
        "bot" => Ty::Bottom,
        "unk" => Ty::Unknown,
        "n" => {
            let name = (*t.get(*at)?).to_owned();
            let exact = *t.get(*at + 1)?;
            *at += 2;
            Ty::Named {
                name,
                exact: (exact != "~").then(|| exact.to_owned()),
            }
        }
        "u" => Ty::Union(many(at)?),
        "tup" => Ty::Tuple(many(at)?),
        "t" => Ty::Type(Box::new(parse_at(t, at, depth + 1)?)),
        "v" => Ty::Vararg(Box::new(parse_at(t, at, depth + 1)?)),
        "tv" => Ty::Var(Box::new(parse_at(t, at, depth + 1)?)),
        _ => return None,
    })
}

/// The nominal hierarchy of the named types in a run: abstract or not, and
/// the names of the supertypes up to `Any`.
#[derive(Debug, Default)]
pub struct Lattice {
    types: HashMap<String, (bool, Vec<String>)>,
}

/// The kinds, the types whose instances are types: what `Type{X}` can overlap.
const KINDS: [&str; 5] = [
    "Core.Type",
    "Core.DataType",
    "Core.UnionAll",
    "Core.Union",
    "Core.TypeofBottom",
];

impl Lattice {
    pub fn insert(&mut self, name: &str, abstract_: bool, supers: Vec<String>) {
        self.types.insert(name.to_owned(), (abstract_, supers));
    }

    fn is_super(&self, sub: &str, sup: &str) -> Option<bool> {
        self.types.get(sub).map(|(_, s)| s.iter().any(|x| x == sup))
    }

    /// May some value have both types? Never false when Julia's answer is non-empty.
    pub fn overlap(&self, a: &Ty, b: &Ty) -> bool {
        use Ty::*;
        match (a, b) {
            (Any | Unknown, _) | (_, Any | Unknown) => true,
            (Bottom, _) | (_, Bottom) => false,
            (Var(ub), x) | (x, Var(ub)) => self.overlap(ub, x),
            (Union(xs), y) | (y, Union(xs)) => xs.iter().any(|x| self.overlap(x, y)),
            (Vararg(x), y) | (y, Vararg(x)) => self.overlap(x, y),
            (Tuple(xs), Tuple(ys)) => self.tuple_overlap(xs, ys),
            // A tuple type spelled as a closed `UnionAll` inside `Type{…}`.
            (Tuple(_), Named { name, .. }) | (Named { name, .. }, Tuple(_))
                if name == "Core.Tuple" =>
            {
                true
            }
            (Tuple(_), _) | (_, Tuple(_)) => false,
            // `Type{X}` holds one value, `X`: two fully known named types overlap
            // only when equal. Only spellings without a tuple, a union or a `where`
            // are canonical: tuples are covariant, so `Tuple{T} where T<:Real` is
            // `Tuple{Real}`, and `Tuple{Union{A,B}}` is `Union{Tuple{A},Tuple{B}}`.
            // `Type{Union{}}` is a singleton too; a variable or anything else may be
            // whatever it overlaps.
            (Type(x), Type(y)) if canonical(x) && canonical(y) => x == y,
            (Type(x), Type(y)) => {
                matches!(**x, Bottom | Var(_))
                    || matches!(**y, Bottom | Var(_))
                    || self.overlap(x, y)
            }
            (Type(_), Named { name, .. }) | (Named { name, .. }, Type(_)) => {
                KINDS.contains(&name.as_str())
            }
            (
                Named {
                    name: na,
                    exact: ea,
                },
                Named {
                    name: nb,
                    exact: eb,
                },
            ) => {
                if na == nb {
                    // Two concrete types overlap only when equal.
                    match (ea, eb, self.types.get(na)) {
                        (Some(x), Some(y), Some((false, _))) => x == y,
                        _ => true,
                    }
                } else {
                    match (self.is_super(na, nb), self.is_super(nb, na)) {
                        (Some(x), Some(y)) => x || y,
                        _ => true,
                    }
                }
            }
        }
    }

    fn tuple_overlap(&self, xs: &[Ty], ys: &[Ty]) -> bool {
        let tail = |v: &[Ty]| match v.last() {
            Some(Ty::Vararg(t)) => Some((**t).clone()),
            _ => None,
        };
        let (tx, ty) = (tail(xs), tail(ys));
        let fx = xs.len() - usize::from(tx.is_some());
        let fy = ys.len() - usize::from(ty.is_some());
        let n = fx.max(fy);
        match (&tx, &ty) {
            (None, None) if fx != fy => return false,
            (None, Some(_)) if fx < fy => return false,
            (Some(_), None) if fy < fx => return false,
            _ => {}
        }
        let at = |v: &[Ty], f: usize, t: &Option<Ty>, i: usize| {
            if i < f { Some(v[i].clone()) } else { t.clone() }
        };
        // Positions past both fixed parts may be empty, so the two tails need not overlap.
        (0..n).all(|i| match (at(xs, fx, &tx, i), at(ys, fy, &ty, i)) {
            (Some(a), Some(b)) => self.overlap(&a, &b),
            _ => true,
        })
    }

    /// Is every value of `a` a value of `b`? True only when sure.
    pub fn subtype(&self, a: &Ty, b: &Ty) -> bool {
        use Ty::*;
        match (a, b) {
            (_, Any) | (Bottom, _) => true,
            (Unknown, _) | (_, Unknown) => false,
            (Union(xs), _) => xs.iter().all(|x| self.subtype(x, b)),
            (_, Union(ys)) => ys.iter().any(|y| self.subtype(a, y)),
            (Var(ub), _) => self.subtype(ub, b),
            (_, Var(_)) => false,
            (Tuple(xs), Tuple(ys)) => {
                xs.len() == ys.len()
                    && xs.iter().zip(ys).all(|(x, y)| match (x, y) {
                        (Vararg(_), _) | (_, Vararg(_)) => x == y && x.ground(),
                        _ => self.subtype(x, y),
                    })
            }
            (Type(_), Type(y)) if matches!(**y, Var(ref ub) if **ub == Any) => true,
            (Type(x), Type(y)) => x == y && x.ground(),
            (
                Named {
                    name: na,
                    exact: ea,
                },
                Named {
                    name: nb,
                    exact: eb,
                },
            ) => {
                if ea.is_some() && ea == eb {
                    return true;
                }
                // Only a supertype without parameters is safe to compare by name.
                match eb {
                    Some(e) if !e.contains('{') => na == nb || self.is_super(na, nb) == Some(true),
                    _ => false,
                }
            }
            _ => false,
        }
    }
}

/// Whether `a` is a proper part of `b`: `a` is surely within `b`, and `b` is
/// not also within `a`. The second half keeps equivalent types that are written
/// differently (`Union{A,B}` and `Union{B,A}`, `Type{T} where T` twice) from
/// each shadowing the other.
fn strictly(l: &Lattice, a: &Ty, b: &Ty) -> bool {
    a != b && l.subtype(a, b) && !l.subtype(b, a)
}

/// Whether adding a method of signature `new` can change what a call of
/// signature `call` reaches, given the signatures of the methods it reached.
/// Not when the two signatures cannot overlap, and not when a reached method
/// covers the whole call and is strictly more specific than the new one, which
/// then never wins. `invoke(f, T, …)` only chooses a method that covers all of
/// `T`, so a method strictly smaller than `T` changes nothing either. `true`
/// whenever it is not sure.
pub fn may_change(l: &Lattice, call: &Ty, invoke: bool, reached: &[&Ty], new: &Ty) -> bool {
    l.overlap(call, new)
        && !(invoke && strictly(l, new, call))
        && !reached
            .iter()
            .any(|m| l.subtype(call, m) && strictly(l, m, new))
}

/// The methods a call can reach among `methods`, in their order: each one
/// whose signature may overlap the call and is not shadowed by another that
/// covers the whole call and is strictly more specific. A method with no
/// signature is reached, and shadows nothing. `invoke` chooses among the
/// methods that may cover its signature.
pub fn reaches(
    l: &Lattice,
    call: &Ty,
    invoke: bool,
    methods: &[(Digest, Option<&Ty>)],
) -> Vec<Digest> {
    let candidate = |m: &Ty| l.overlap(call, m) && !(invoke && strictly(l, m, call));
    let covering: Vec<(Digest, &Ty)> = methods
        .iter()
        .filter_map(|(id, ty)| Some((*id, (*ty)?)))
        .filter(|(_, ty)| l.subtype(call, ty))
        .collect();
    methods
        .iter()
        .filter(|(id, ty)| match ty {
            None => true,
            Some(m) => {
                candidate(m) && !covering.iter().any(|(n, ty)| n != id && strictly(l, ty, m))
            }
        })
        .map(|(id, _)| *id)
        .collect()
}

/// A type the signatures name: whether it is abstract and its supertypes up
/// to `Any`. Without these the lattice assumes two names may overlap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub name: String,
    pub abstract_: bool,
    pub supers: Vec<String>,
}

/// The signature of a method or of a call: a tuple type, and what is known of
/// the types in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub ty: Ty,
    pub types: Vec<TypeDecl>,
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
    }
    l
}

fn write_signature(w: &mut Writer, s: &Signature) {
    let o = w.open("sig");
    let mut tokens = Vec::new();
    s.ty.tokens(&mut tokens);
    for t in tokens {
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
        w.close(o);
    }
}

fn read_signature(r: &mut Reader<'_>) -> Option<Signature> {
    let mut sig = r.enter("sig").ok()?;
    let mut tokens = Vec::new();
    while !sig.is_empty() {
        tokens.push(sig.expect_str("t").ok()?);
    }
    let mut at = 0;
    let ty = parse_tokens(&tokens, &mut at).filter(|_| at == tokens.len())?;
    let mut types = Vec::new();
    while !r.is_empty() {
        let mut d = r.enter("type").ok()?;
        let name = d.expect_str("name").ok()?.to_string();
        let abstract_ = d.expect("abstract").ok()? != 0u64.to_le_bytes();
        let mut supers = Vec::new();
        while !d.is_empty() {
            supers.push(d.expect_str("super").ok()?.to_string());
        }
        types.push(TypeDecl {
            name,
            abstract_,
            supers,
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

/// The signature recorded for a method, if any.
fn signature_in<T: ReadTx + ?Sized>(tx: &T, method: &Digest) -> Result<Option<Signature>> {
    let facts = tx.facts_of(method)?;
    let newest = facts
        .iter()
        .filter(|f| f.kind == SIGNATURE)
        .max_by_key(|f| (f.derived_at, f.id));
    Ok(newest.and_then(|f| read_signature(&mut Reader::new(&f.value))))
}

/// Whether the table of `d`'s generic function has changed since its world in
/// a way that can alter what its call reaches: a method it reached is gone, or
/// a new one [`may_change`] it. `current` are the function's methods now.
fn stale_in<T: ReadTx + ?Sized>(tx: &T, d: &Dispatch, then: &[Digest]) -> Result<bool> {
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
        let facts: Vec<Fact> = signatures
            .iter()
            .map(|(method, s)| {
                let mut w = Writer::new();
                write_signature(&mut w, s);
                let inputs = vec![Input::Content(*method)];
                Fact::new(SIGNATURE, *method, w.finish(), BY, inputs, at)
            })
            .collect();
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
        self.backend().read(|tx| stale_in(tx, &d, &then))
    }

    pub fn signature(&self, method: &Digest) -> Result<Option<Signature>> {
        self.backend().read(|tx| signature_in(tx, method))
    }

    /// Resolves each call in the current world and records it as a fact.
    /// Returns the world and the facts, in the order of `calls`.
    pub fn record_dispatch(&self, calls: &[Call]) -> Result<(Digest, Vec<Fact>)> {
        let world = self.snapshot_world()?;
        let at = now();
        type Table = Vec<(Digest, Option<Signature>)>;
        let mut tables: HashMap<NominalId, (u64, Table)> = HashMap::new();
        let mut facts = Vec::new();
        for call in calls {
            if let Entry::Vacant(slot) = tables.entry(call.generic) {
                let members = self.world_members(&world, &call.generic)?;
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
            let inputs = vec![Input::Relation {
                nominal: call.generic,
                version: *version,
            }];
            facts.push(Fact::new(DISPATCH, call.caller, w.finish(), BY, inputs, at));
        }
        self.record_facts(&facts)?;
        Ok((world, facts))
    }
}

#[cfg(test)]
mod rule_tests {
    use super::*;

    fn lattice() -> Lattice {
        let mut l = Lattice::default();
        l.insert("A", true, vec![]);
        l.insert("B", false, vec!["A".into()]);
        l.insert("C", false, vec!["A".into()]);
        l
    }

    fn named(n: &str) -> Ty {
        Ty::Named {
            name: n.into(),
            exact: Some(n.into()),
        }
    }

    fn one(t: Ty) -> Ty {
        Ty::Tuple(vec![t])
    }

    fn id(n: usize) -> Digest {
        Digest::of(&n.to_le_bytes())
    }

    #[test]
    fn equivalent_signatures_do_not_shadow_each_other() {
        let l = lattice();
        let union = |a, b| one(Ty::Union(vec![named(a), named(b)]));
        let any_type = || one(Ty::Type(Box::new(Ty::Var(Box::new(Ty::Any)))));
        let pairs = [
            (union("B", "C"), union("C", "B"), one(named("B"))),
            (any_type(), any_type(), one(Ty::Type(Box::new(named("B"))))),
        ];
        for (x, y, call) in pairs {
            let methods = [(id(1), Some(&x)), (id(2), Some(&y))];
            assert_eq!(reaches(&l, &call, false, &methods), [id(1), id(2)]);
            // A new method equivalent to a reached one may win the call.
            assert!(may_change(&l, &call, false, &[&x], &y));
            assert!(may_change(&l, &call, true, &[&x], &y));
        }
    }

    /// Over every call and every three methods from a small pool of types.
    #[test]
    fn a_covered_call_always_reaches_a_method() {
        let l = lattice();
        let (a, b, c) = (named("A"), named("B"), named("C"));
        let var = |t: &Ty| Ty::Var(Box::new(t.clone()));
        let ty = |t: &Ty| Ty::Type(Box::new(t.clone()));
        let mut pool = vec![
            Ty::Any,
            Ty::Unknown,
            a.clone(),
            b.clone(),
            c.clone(),
            var(&Ty::Any),
            var(&a),
            var(&b),
            ty(&b),
            ty(&var(&Ty::Any)),
            ty(&var(&a)),
        ];
        for u in [[&a, &b], [&b, &c], [&c, &b]] {
            pool.push(Ty::Union(u.map(Clone::clone).to_vec()));
        }
        pool.push(Ty::Union(vec![var(&a), a.clone()]));
        let pool: Vec<Ty> = pool.into_iter().map(one).collect();
        for call in &pool {
            for x in &pool {
                for y in &pool {
                    for z in &pool {
                        let methods = [(id(1), Some(x)), (id(2), Some(y)), (id(3), Some(z))];
                        if methods.iter().any(|(_, m)| l.subtype(call, m.unwrap())) {
                            assert!(
                                !reaches(&l, call, false, &methods).is_empty(),
                                "{call:?} {x:?} {y:?} {z:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
