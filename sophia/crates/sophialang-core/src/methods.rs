//! Multiple dispatch: which methods of a table a call can reach, and whether a
//! new method can change that (SP-006, SR-59). The store records what this
//! says, and the interpreter runs by it. See `methods.md`.

use std::borrow::Cow;
use std::collections::HashMap;

use sophia_hash::Digest;

use crate::load::Definitions;
use crate::samples::builtin;
use crate::well_formed::is_builtin_type;
use crate::{Binder, Body, Definition, Kind, Term, Usage};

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
        Ty::from_tokens(&text.split(' ').collect::<Vec<_>>())
    }

    /// Reads what [`Ty::tokens`] gives.
    pub fn from_tokens(tokens: &[&str]) -> std::result::Result<Ty, TypeError> {
        let mut at = 0;
        match parse_at(tokens, &mut at, 0) {
            Some(ty) if at == tokens.len() => Ok(ty),
            _ => Err(TypeError {
                at,
                text: tokens.join(" "),
            }),
        }
    }

    /// The tokens [`Ty::from_tokens`] reads, not joined: a type's spelling
    /// may hold a space.
    pub fn tokens(&self) -> Vec<Cow<'_, str>> {
        let mut out = Vec::new();
        self.write_tokens(&mut out);
        out
    }

    fn write_tokens<'a>(&'a self, out: &mut Vec<Cow<'a, str>>) {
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
                xs.iter().for_each(|x| x.write_tokens(out));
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
                x.write_tokens(out);
            }
        }
    }

    /// True when the type contains no variable, no unknown and no partly known name,
    /// so that structural equality is type equality.
    pub fn ground(&self) -> bool {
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

/// What a method takes, as a run can see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodType {
    /// A tuple with one type for each parameter; [`Ty::Unknown`] for one that
    /// a run cannot tell.
    pub ty: Ty,
    /// Why there is one. Such a method must never be chosen: nothing would
    /// say that its arguments are of its types (SP-016).
    pub unseen: Option<&'static str>,
}

impl Ty {
    /// The values of a `data`, a struct or a built-in type, whatever it is
    /// applied to: a value does not know that.
    pub fn values_of(id: &Digest) -> Ty {
        Ty::concrete(&id.to_hex())
    }

    /// The types themselves.
    pub fn types() -> Ty {
        Ty::concrete("Type")
    }

    /// Every function.
    pub fn functions() -> Ty {
        Ty::concrete("Function")
    }

    fn concrete(name: &str) -> Ty {
        Ty::Named {
            name: name.into(),
            exact: Some(name.into()),
        }
    }
}

impl Lattice {
    /// Says of every named type in `ty` that it is concrete, as all of
    /// sophialang's types are until B-115.
    pub fn insert_concrete(&mut self, ty: &Ty) {
        match ty {
            Ty::Tuple(xs) => xs.iter().for_each(|x| self.insert_concrete(x)),
            Ty::Named { name, .. } => self.insert(name, false, Vec::new()),
            _ => {}
        }
    }
}

/// How many shorthands (`const Number::Type = Float64`) a type may go through.
const MAX_SHORTHANDS: usize = 64;

/// The parameters of a method, with their types: as many as its body names.
///
/// The signature alone does not say it. `method f(x::Int64)::(Int64 --> Int64)`
/// takes one argument and gives a function, unless its body is itself `y -> …`,
/// which is the same term as a second parameter.
pub fn parameters(def: &Definition) -> Vec<(&Binder, &Term)> {
    let mut out = Vec::new();
    let mut body = match &def.body {
        Body::Term(t) => t,
        _ => return out,
    };
    let mut ty = def.ty.as_ref();
    while let (
        Term::Lam { body: rest, .. },
        Some(Term::Pi {
            binder,
            domain,
            codomain,
        }),
    ) = (body, ty)
    {
        out.push((binder, domain.as_ref()));
        (body, ty) = (rest, Some(codomain.as_ref()));
    }
    out
}

/// What the method `def` takes; `group` as in [`Definitions::load`].
///
/// A run sees a parameter that is `Any`, a built-in type, a `data` or a
/// struct, or a `data` of type parameters `{A::Type}` that are each named
/// once: `List(A)` is every list. `List(Int64)`, `f({A::Type}, x::A, y::A)`
/// and function types it cannot see.
pub fn method_type(defs: &dyn Definitions, def: &Definition, group: &[Digest]) -> MethodType {
    let params: Vec<(bool, &Term)> = parameters(def)
        .into_iter()
        .map(|(b, ty)| (b.usage == Usage::Zero, ty))
        .collect();
    let named_by = |k: usize, t: &Term| match t {
        Term::Var(i) => k.checked_sub(*i as usize + 1),
        _ => None,
    };
    let mut uses = vec![0; params.len()];
    for (k, (_, domain)) in params.iter().enumerate() {
        let args = match domain {
            Term::App(_, args) => args.as_slice(),
            t => std::slice::from_ref(*t),
        };
        for p in args.iter().filter_map(|t| named_by(k, t)) {
            uses[p] += 1;
        }
    }
    let free = |k: usize, t: &Term| {
        let p = named_by(k, t);
        p.is_some_and(|p| uses[p] == 1 && params[p].0 && matches!(params[p].1, Term::Type(_)))
    };
    let mut unseen = None;
    let types = params.iter().enumerate().map(|(k, (erased, domain))| {
        let seen = match domain {
            Term::Type(_) => Ok(Ty::types()),
            _ if *erased => Err("an erased parameter that is no type"),
            Term::Var(_) if free(k, domain) => Ok(Ty::Any),
            Term::Var(_) => Err("a type parameter that is named twice or not erased"),
            Term::Pi { .. } => Err("a function type"),
            Term::App(head, args) => {
                if args.iter().all(|a| free(k, a)) {
                    values(defs, head, group)
                } else {
                    Err("a type argument, which a value does not keep")
                }
            }
            t => values(defs, t, group),
        };
        seen.unwrap_or_else(|why| {
            unseen.get_or_insert(why);
            Ty::Unknown
        })
    });
    MethodType {
        ty: Ty::Tuple(types.collect()),
        unseen,
    }
}

/// What a table of methods may not ask of a call, by the methods' places.
#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    /// It would look at what a run cannot see (SP-016).
    Unseen(usize, &'static str),
    /// Some calls fit the method and an earlier one, and neither is more
    /// specific.
    Ambiguous(usize, usize),
}

/// The faults of one generic function's methods, for `sophia build` and for a
/// save (Generic Functions and Structs §5).
pub fn table_faults(table: &[MethodType]) -> Vec<Fault> {
    let mut faults = Vec::new();
    let mut seen: Vec<(usize, &[Ty])> = Vec::new();
    for (i, m) in table.iter().enumerate() {
        if let Some(why) = m.unseen {
            faults.push(Fault::Unseen(i, why));
            continue;
        }
        let Ty::Tuple(a) = &m.ty else { continue };
        for (first, b) in &seen {
            let Some(both) = meet(a, b) else { continue };
            let below = both == *a || both == *b;
            let decided = !below
                && table
                    .iter()
                    .any(|t| matches!(&t.ty, Ty::Tuple(t) if *t == both));
            if a != b && (decided || below) {
                continue;
            }
            faults.push(Fault::Ambiguous(i, *first));
        }
        seen.push((i, a));
    }
    faults
}

/// The arguments that two lists of parameters both take. Every type is
/// `Any` or concrete (B-115).
fn meet(a: &[Ty], b: &[Ty]) -> Option<Vec<Ty>> {
    if a.len() != b.len() {
        return None;
    }
    let one = |(a, b): (&Ty, &Ty)| match (a, b) {
        (Ty::Any, t) | (t, Ty::Any) => Some(t.clone()),
        (a, b) => (a == b).then(|| a.clone()),
    };
    a.iter().zip(b).map(one).collect()
}

/// The values of a named type.
fn values(defs: &dyn Definitions, t: &Term, group: &[Digest]) -> Result<Ty, &'static str> {
    let mut at = (t.clone(), group.to_vec());
    for _ in 0..MAX_SHORTHANDS {
        let id = match &at.0 {
            Term::Ref(d) => *d,
            Term::Member(k) => *at.1.get(*k as usize).ok_or("a type that does not exist")?,
            Term::Nominal(id) if *id == builtin("Any") => return Ok(Ty::Any),
            Term::Nominal(id) if is_builtin_type(id) => return Ok(Ty::values_of(id)),
            Term::Nominal(id) => {
                let layout = defs.declaration(id).and_then(|d| defs.load(&d));
                return match layout {
                    Some((d, _)) if d.kind == Kind::Layout => Ok(Ty::values_of(id)),
                    _ => Err("a type without a layout"),
                };
            }
            _ => return Err("a type that is computed"),
        };
        let (def, group) = defs.load(&id).ok_or("a type that is not in the store")?;
        match (def.kind, def.body) {
            (Kind::Data, _) => return Ok(Ty::values_of(&id)),
            (Kind::Constant, Body::Term(t)) => at = (t, group),
            _ => return Err("a type that is computed"),
        }
    }
    Err("a type that is computed")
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
