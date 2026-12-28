//! Multiple dispatch: which methods of a table a call can reach, and whether a
//! new method can change that (SP-006, SR-59). The store records what this
//! says, and the interpreter runs by it. See `methods.md`.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use sophia_hash::{Digest, NominalId};

use crate::load::Definitions;
use crate::samples::builtin;
use crate::signatures;
pub use crate::signatures::{Declared, Meet, Rise};
use crate::well_formed::{ABSTRACT, TYPES, below, builtin_parent, is_builtin_type, is_sort};
use crate::{Binder, Body, Definition, Kind, Term, Usage};

/// The methods of generic functions, as one state of the store has them.
pub trait World {
    /// `None` when it has no such generic function.
    fn methods(&self, generic: &NominalId) -> Option<Vec<Digest>>;
}

/// The world without generic functions.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoMethods;

impl World for NoMethods {
    fn methods(&self, _: &NominalId) -> Option<Vec<Digest>> {
        None
    }
}

impl World for HashMap<NominalId, Vec<Digest>> {
    fn methods(&self, generic: &NominalId) -> Option<Vec<Digest>> {
        self.get(generic).cloned()
    }
}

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
    /// A sophialang type and its type arguments. Among these, `Unknown` is a
    /// type that is not said, and `Any` only the type `Any` itself.
    Applied {
        name: String,
        args: Vec<Ty>,
    },
    /// A method's type parameter that it names more than once: the same type
    /// in each place.
    Param(u32),
    /// A value of the type that this parameter is inside another parameter's
    /// type: `x` in `f({A::Type}, x::A, xs::Array(A))`. An `Array(Any)` takes
    /// every `x`.
    Within(u32),
    /// A signature whose type parameters have bounds: `Param(k)` is within
    /// the type of its bound.
    Where {
        bounds: Vec<(u32, Ty)>,
        of: Box<Ty>,
    },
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
            Ty::Applied { name, args } => {
                out.push("a".into());
                out.push(name.as_str().into());
                out.push(args.len().to_string().into());
                args.iter().for_each(|x| x.write_tokens(out));
            }
            Ty::Param(k) => {
                out.push("p".into());
                out.push(k.to_string().into());
            }
            Ty::Within(k) => {
                out.push("w".into());
                out.push(k.to_string().into());
            }
            Ty::Where { bounds, of } => {
                out.push("wh".into());
                out.push(bounds.len().to_string().into());
                for (k, b) in bounds {
                    out.push(k.to_string().into());
                    b.write_tokens(out);
                }
                of.write_tokens(out);
            }
        }
    }

    /// True when the type contains no variable, no unknown and no partly known name,
    /// so that structural equality is type equality.
    pub fn ground(&self) -> bool {
        match self {
            Ty::Any | Ty::Bottom => true,
            Ty::Unknown | Ty::Var(_) | Ty::Param(_) | Ty::Within(_) | Ty::Where { .. } => false,
            Ty::Named { exact, .. } => exact.is_some(),
            Ty::Union(xs) | Ty::Tuple(xs) | Ty::Applied { args: xs, .. } => {
                xs.iter().all(Ty::ground)
            }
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

/// How deep a type that is read from a term may nest: within `MAX_DEPTH`, as
/// it is stored inside a tuple.
const MAX_ARGUMENTS: usize = 50;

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
        "a" => {
            let name = (*t.get(*at)?).to_owned();
            *at += 1;
            let args = many(at)?;
            Ty::Applied { name, args }
        }
        "wh" => {
            let n: usize = t.get(*at)?.parse().ok()?;
            *at += 1;
            let mut bounds = Vec::new();
            for _ in 0..n {
                let k = t.get(*at)?.parse().ok()?;
                *at += 1;
                bounds.push((k, parse_at(t, at, depth + 1)?));
            }
            let of = Box::new(parse_at(t, at, depth + 1)?);
            Ty::Where { bounds, of }
        }
        "p" | "w" => {
            let k = t.get(*at)?.parse().ok()?;
            *at += 1;
            if tok == "p" {
                Ty::Param(k)
            } else {
                Ty::Within(k)
            }
        }
        _ => return None,
    })
}

/// The nominal hierarchy of the named types in a run: abstract or not, and
/// the names of the supertypes up to `Any`.
#[derive(Debug, Default)]
pub struct Lattice {
    types: HashMap<String, (bool, Vec<String>)>,
    /// sophialang's types, for [`crate::signatures`].
    declared: signatures::Types,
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
        if !abstract_ && supers.is_empty() {
            self.declare(name, false, None);
        }
        self.types.insert(name.to_owned(), (abstract_, supers));
    }

    /// Says of a sophialang type whether it is abstract, and its parent:
    /// `Param(i)` in it is the type's own argument `i`.
    pub fn declare(&mut self, name: &str, abstract_: bool, parent: Option<Ty>) {
        let d = Declared { abstract_, parent };
        self.declared.insert(name.to_owned(), d);
    }

    #[cfg(test)]
    pub(crate) fn declared(&self) -> &signatures::Types {
        &self.declared
    }

    fn is_super(&self, sub: &str, sup: &str) -> Option<bool> {
        self.types.get(sub).map(|(_, s)| s.iter().any(|x| x == sup))
    }

    /// May some value have both types? Never false when Julia's answer is non-empty.
    pub fn overlap(&self, a: &Ty, b: &Ty) -> bool {
        use Ty::*;
        if signatures::ours(&self.declared, a, b) {
            return self.meet(a, b).is_some();
        }
        match (a, b) {
            (Any | Unknown, _) | (_, Any | Unknown) => true,
            (Bottom, _) | (_, Bottom) => false,
            (Var(ub), x) | (x, Var(ub)) => self.overlap(ub, x),
            (Union(xs), y) | (y, Union(xs)) => xs.iter().any(|x| self.overlap(x, y)),
            (Vararg(x), y) | (y, Vararg(x)) => self.overlap(x, y),
            (Tuple(xs), Tuple(ys)) => self.tuple_overlap(xs, ys),
            // Beside a type that only Julia has.
            (Applied { .. } | Param(_) | Within(_) | Where { .. }, _)
            | (_, Applied { .. } | Param(_) | Within(_) | Where { .. }) => true,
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
        if signatures::ours(&self.declared, a, b) {
            let one = signatures::tuple;
            return signatures::within(&self.declared, &one(a), &one(b));
        }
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

impl Ty {
    /// Whether it says the whole type of a value, given its parameters. One
    /// function's type is not another's, and a run does not know them.
    fn exact(&self) -> bool {
        match self {
            Ty::Unknown => false,
            Ty::Named { name, .. } => name != FUNCTION,
            Ty::Applied { args, .. } => args.iter().all(Ty::exact),
            _ => true,
        }
    }

    /// With other types for its parameters.
    pub fn renamed(&self, to: &mut dyn FnMut(u32) -> Ty) -> Ty {
        match self {
            Ty::Param(k) => to(*k),
            Ty::Within(k) => match to(*k) {
                Ty::Param(k) => Ty::Within(k),
                t => t,
            },
            Ty::Applied { name, args } => Ty::Applied {
                name: name.clone(),
                args: args.iter().map(|x| x.renamed(to)).collect(),
            },
            t => t.clone(),
        }
    }

    /// Each place where it names a parameter.
    pub(crate) fn params(&self, see: &mut dyn FnMut(u32)) {
        match self {
            Ty::Param(k) | Ty::Within(k) => see(*k),
            Ty::Applied { args, .. } => args.iter().for_each(|x| x.params(see)),
            _ => {}
        }
    }
}

impl Lattice {
    /// What two methods' parameters both take, written as [`method_type`]
    /// writes it; `None` when there is nothing. Too wide where no signature
    /// says it: of a type and a value within a parameter that stays open,
    /// this is the type or one above it.
    pub fn meet(&self, a: &Ty, b: &Ty) -> Option<Meet> {
        let one = signatures::tuple;
        signatures::meet(&self.declared, &one(a), &one(b))
    }

    /// The named type `name`, given `takes` type arguments, as an instance of
    /// the type `above`: `Param(i)` in it is the argument `i`. For a checker,
    /// whose arguments may be more than a [`Ty`] can say.
    pub fn rise(&self, name: &Digest, takes: usize, above: &Digest) -> Rise {
        let from = match takes {
            0 => Ty::values_of(name),
            n => Ty::applied(name, (0..n as u32).map(Ty::Param).collect()),
        };
        signatures::rise(&self.declared, &from, takes as u32, &above.to_hex())
    }

    /// Whether the type `t` is within `bound` (both read with
    /// [`Lattice::declare_from`]), as a type parameter `T<:bound`
    /// asks: `None` when what is known of `t` does not say.
    pub fn within_bound(&self, t: &Ty, bound: &Ty) -> Option<bool> {
        if *bound == Ty::Any {
            return Some(true);
        }
        let given = Ty::Tuple(vec![Ty::type_itself(t.clone())]);
        let asked = Ty::Where {
            bounds: vec![(0, bound.clone())],
            of: Box::new(Ty::Tuple(vec![Ty::type_itself(Ty::Param(0))])),
        };
        if self.subtype(&given, &asked) {
            return Some(true);
        }
        (!self.overlap(&given, &asked)).then_some(false)
    }

    /// Whether some call may fit two methods of `table`, `a` and `b`, with
    /// neither more specific and no third that takes these calls.
    pub fn ambiguous<'a>(&self, a: &Ty, b: &Ty, table: impl IntoIterator<Item = &'a Ty>) -> bool {
        let Some(Meet { ty: both, .. }) = self.meet(a, b) else {
            return false;
        };
        // `meet` may be too wide, so `both == a` does not say this.
        if strictly(self, a, b) || strictly(self, b, a) {
            return false;
        }
        let decides = strictly(self, &both, a) && strictly(self, &both, b);
        !(decides && table.into_iter().any(|t| *t == both))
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

/// The name of the type of every function: a run does not know more of one.
const FUNCTION: &str = "Function";

pub(crate) fn is_function(name: &str) -> bool {
    name == FUNCTION
}

/// The name of [`Ty::type_itself`].
const TYPE_ITSELF: &str = "TypeOf";

/// Why a run cannot see what a parameter asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unseen {
    pub why: &'static str,
    /// The type whose constructors would have to keep the argument.
    pub erased_by: Option<Digest>,
}

impl From<&'static str> for Unseen {
    fn from(why: &'static str) -> Unseen {
        Unseen {
            why,
            erased_by: None,
        }
    }
}

/// What a method takes, as a run can see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodType {
    /// A tuple with one type for each parameter; [`Ty::Unknown`] for one that
    /// a run cannot tell.
    pub ty: Ty,
    /// Why there is one. Such a method must never be chosen: nothing would
    /// say that its arguments are of its types (SP-016).
    pub unseen: Option<Unseen>,
}

impl Ty {
    /// The values of a `data`, a struct or a built-in type, whatever it is
    /// applied to.
    pub fn values_of(id: &Digest) -> Ty {
        Ty::concrete(&id.to_hex())
    }

    /// The values of a type with these arguments.
    pub fn applied(id: &Digest, args: Vec<Ty>) -> Ty {
        Ty::Applied {
            name: id.to_hex(),
            args,
        }
    }

    /// The types themselves.
    pub fn types() -> Ty {
        Ty::concrete("Type")
    }

    /// The type `t` as an argument: one of [`Ty::types`].
    pub fn type_itself(t: Ty) -> Ty {
        Ty::Applied {
            name: TYPE_ITSELF.into(),
            args: vec![t],
        }
    }

    /// `t` of [`Ty::type_itself`].
    pub fn type_of_type(&self) -> Option<&Ty> {
        match self {
            Ty::Applied { name, args } if name == TYPE_ITSELF => args.first(),
            _ => None,
        }
    }

    /// Every function.
    pub fn functions() -> Ty {
        Ty::concrete(FUNCTION)
    }

    fn concrete(name: &str) -> Ty {
        Ty::Named {
            name: name.into(),
            exact: Some(name.into()),
        }
    }

    /// The names of the types in it.
    fn names(&self, see: &mut dyn FnMut(&str)) {
        match self {
            Ty::Named { name, .. } => see(name),
            Ty::Applied { name, args } => {
                see(name);
                args.iter().for_each(|x| x.names(see));
            }
            Ty::Union(xs) | Ty::Tuple(xs) => xs.iter().for_each(|x| x.names(see)),
            Ty::Type(x) | Ty::Vararg(x) | Ty::Var(x) => x.names(see),
            Ty::Where { bounds, of } => {
                bounds.iter().for_each(|b| b.1.names(see));
                of.names(see);
            }
            Ty::Any | Ty::Bottom | Ty::Unknown | Ty::Param(_) | Ty::Within(_) => {}
        }
    }
}

impl Lattice {
    /// Reads what `defs` says of the types that a signature names, and of
    /// the types that these are within. Gives the nominal ones, which can
    /// get another parent; one that is not there may be anything.
    pub fn declare_from(&mut self, defs: &dyn Definitions, ty: &Ty) -> BTreeSet<NominalId> {
        let mut read = BTreeSet::new();
        let mut names = Vec::new();
        ty.names(&mut |n| names.push(n.to_string()));
        let mut done = HashSet::new();
        while let Some(name) = names.pop() {
            if !done.insert(name.clone()) {
                continue;
            }
            let id: Option<Digest> = name.parse().ok();
            if let Some(id) = id.filter(|id| defs.declaration(id).is_some()) {
                read.insert(id);
            }
            if !self.declared.contains_key(&name) {
                let found = match id {
                    Some(id) => declared(defs, &id),
                    // The types of types and of functions.
                    None => Some(Declared {
                        abstract_: name == "Type",
                        parent: (name == TYPE_ITSELF).then(Ty::types),
                    }),
                };
                let Some(d) = found else { continue };
                self.types.insert(name.clone(), (d.abstract_, Vec::new()));
                self.declared.insert(name.clone(), d);
            }
            if let Some(p) = &self.declared[&name].parent {
                p.names(&mut |n| names.push(n.to_string()));
            }
        }
        read
    }

    /// What it knows of sophialang's types, by name.
    pub fn declarations(&self) -> impl Iterator<Item = (&str, &Declared)> {
        self.declared.iter().map(|(n, d)| (n.as_str(), d))
    }
}

/// Whether a type is abstract, and its parent.
pub fn declared(defs: &dyn Definitions, id: &Digest) -> Option<Declared> {
    if let Some(name) = TYPES.iter().find(|n| builtin(n) == *id) {
        return Some(Declared {
            abstract_: ABSTRACT.contains(name),
            parent: builtin_parent(name).map(|p| Ty::values_of(&builtin(p))),
        });
    }
    let (def, group) = defs.load(&defs.declaration(id).unwrap_or(*id))?;
    if !matches!(def.kind, Kind::Data | Kind::Layout | Kind::Abstract) {
        return None;
    }
    let mut takes = 0;
    let mut last = def.ty.as_ref();
    while let Some(Term::Pi { codomain, .. }) = last {
        takes += 1;
        last = Some(codomain);
    }
    let var = |i: u32| (i < takes).then(|| takes - i - 1);
    let parent = last.and_then(below).map(|p| {
        let mut r = Reader::new(defs);
        r.read(p, &group, Some(&var), 0)
    });
    Some(Declared {
        abstract_: def.kind == Kind::Abstract,
        parent: parent.transpose().ok()?,
    })
}

/// The bounds that a declared type or a constructor's type gives its type
/// parameters, by their places: `Param(i)` in one is the argument `i`. One
/// that a [`Ty`] cannot say is left out.
pub fn bounds(defs: &dyn Definitions, mut ty: &Term, group: &[Digest]) -> Vec<(usize, Ty)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Term::Pi {
        domain, codomain, ..
    } = ty
    {
        if let Some(b) = below(domain) {
            let var = |i: u32| (at as u32).checked_sub(i + 1);
            if let Ok(b) = Reader::new(defs).read(b, group, Some(&var), 0) {
                out.push((at, b));
            }
        }
        at += 1;
        ty = codomain;
    }
    out
}

/// What a table of methods may not ask of a call, by the methods' places.
#[derive(Debug, PartialEq, Eq)]
pub enum Fault {
    /// It would look at what a run cannot see (SP-016).
    Unseen(usize, Unseen),
    /// Some calls fit the method and an earlier one, and neither is more
    /// specific.
    Ambiguous(usize, usize),
}

/// The faults of one generic function's methods, for `sophia build` and for a
/// save (Generic Functions and Structs §5).
pub fn table_faults(defs: &dyn Definitions, table: &[MethodType]) -> Vec<Fault> {
    let signatures = || table.iter().filter(|m| m.unseen.is_none()).map(|m| &m.ty);
    let mut lattice = Lattice::default();
    for t in signatures() {
        lattice.declare_from(defs, t);
    }
    let mut faults = Vec::new();
    let mut seen: Vec<(usize, &Ty)> = Vec::new();
    for (i, m) in table.iter().enumerate() {
        if let Some(u) = &m.unseen {
            faults.push(Fault::Unseen(i, *u));
            continue;
        }
        for (first, b) in &seen {
            if lattice.ambiguous(&m.ty, b, signatures()) {
                faults.push(Fault::Ambiguous(i, *first));
            }
        }
        seen.push((i, &m.ty));
    }
    faults
}

/// What `u` says of a method, for a message. `erased_by` is the name of the
/// type that would have to keep the argument, if there is one.
pub fn unseen_message(u: &Unseen, erased_by: Option<&str>) -> String {
    let keep = erased_by.map(|name| {
        format!(
            " (`{name}` keeps it when it is declared with `(A::Type)` instead of `{{A::Type}}`)"
        )
    });
    format!("its parameters name {}{}", u.why, keep.unwrap_or_default())
}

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
/// struct, a type parameter `A`, and the type arguments that a `data` keeps
/// ([`keeps`]). Of one that it erases, `List(A)` with an `A` that is named
/// nowhere else asks for nothing; `List(Int64)` cannot be seen. Nor can a
/// function type.
pub fn method_type(defs: &dyn Definitions, def: &Definition, group: &[Digest]) -> MethodType {
    let params = parameters(def);
    let read = |k: usize| -> Result<Ty, Unseen> {
        let (binder, domain) = params[k];
        if is_sort(domain) {
            // Only one with a bound asks which type it is.
            let asks = binder.usage != Usage::Zero && below(domain).is_some();
            return Ok(match asks {
                true => Ty::type_itself(Ty::Param(k as u32)),
                false => Ty::types(),
            });
        }
        if binder.usage == Usage::Zero {
            return Err("an erased parameter that is no type".into());
        }
        let var = |i: u32| {
            let p = k.checked_sub(i as usize + 1)?;
            is_sort(params[p].1).then_some(p as u32)
        };
        Reader::new(defs).read(domain, group, Some(&var), 0)
    };
    let types: Vec<Result<Ty, Unseen>> = (0..params.len()).map(read).collect();
    // A type parameter's bound, and what it names.
    let mut bounds: Vec<(u32, Ty)> = Vec::new();
    let mut unseen = None;
    for (k, (_, domain)) in params.iter().enumerate() {
        let Some(b) = below(domain) else { continue };
        let var = |i: u32| {
            let p = k.checked_sub(i as usize + 1)?;
            is_sort(params[p].1).then_some(p as u32)
        };
        match Reader::new(defs).read(b, group, Some(&var), 0) {
            Ok(Ty::Any) => {}
            Ok(t) => bounds.push((k as u32, t)),
            Err(why) => drop(unseen.get_or_insert(why)),
        }
    }
    let mut uses = HashMap::<u32, usize>::new();
    let all = types.iter().flatten().chain(bounds.iter().map(|b| &b.1));
    all.for_each(|t| t.params(&mut |k| *uses.entry(k).or_default() += 1));
    // One that is named nowhere else asks for nothing.
    let free = |x: &Ty| {
        let bounded = |k: &u32| bounds.iter().any(|b| b.0 == *k);
        matches!(x, Ty::Param(k) if uses[k] == 1 && !bounded(k))
    };
    let seen = |t: Ty| {
        let Ty::Applied { name, args } = &t else {
            return Ok(t);
        };
        if args.iter().all(free) {
            return Ok(t);
        }
        if name == TYPE_ITSELF {
            return Ok(t);
        }
        let id: Option<Digest> = name.parse().ok();
        // An abstract type asks the type within it, when the call is there.
        if id
            .and_then(|id| declared(defs, &id))
            .is_some_and(|d| d.abstract_)
        {
            return Ok(t);
        }
        let kept = id.map(|id| keeps(defs, &id)).unwrap_or_default();
        let mut asked = args.iter().enumerate().filter(|(_, x)| !free(x));
        if asked.all(|(i, _)| kept.get(i) == Some(&true)) {
            Ok(t)
        } else {
            Err(Unseen {
                why: "a type argument that its type erases",
                erased_by: id,
            })
        }
    };
    let mut shown = Vec::new();
    for t in types {
        shown.push(t.and_then(seen).unwrap_or_else(|why| {
            unseen.get_or_insert(why);
            Ty::Unknown
        }));
    }
    for (_, b) in &bounds {
        if let Err(why) = seen(b.clone()) {
            unseen.get_or_insert(why);
        }
    }
    // The type parameters that an argument says something about.
    let mut told = Vec::new();
    shown.iter().for_each(|t| t.params(&mut |k| told.push(k)));
    let mut at = 0;
    while let Some(k) = told.get(at).copied() {
        for (_, b) in bounds.iter().filter(|b| b.0 == k) {
            b.params(&mut |k| {
                if !told.contains(&k) {
                    told.push(k);
                }
            });
        }
        at += 1;
    }
    if !bounds.iter().all(|b| told.contains(&b.0)) {
        unseen.get_or_insert("a bound of a type that no argument shows".into());
    }
    let of = Ty::Tuple(shown);
    let written = match bounds.is_empty() {
        true => of,
        false => Ty::Where {
            bounds,
            of: Box::new(of),
        },
    };
    let mut lattice = Lattice::default();
    lattice.declare_from(defs, &written);
    let ty = signatures::canonical(&lattice.declared, &written);
    if ty.is_none() {
        unseen.get_or_insert("types that no call can have".into());
    }
    MethodType {
        ty: ty.unwrap_or_else(|| Ty::Tuple(vec![Ty::Unknown; params.len()])),
        unseen,
    }
}

/// Which type arguments a value of the type says. A `data` keeps one when
/// each of its constructors has it: as a parameter `(A::Type)`, which it
/// keeps while the program runs, or written out, as `Array(Int64)`.
pub fn keeps(defs: &dyn Definitions, ty: &Digest) -> Vec<bool> {
    // Built in, so there is no definition to read it from.
    if ["Vector", "Matrix"].map(builtin).contains(ty) {
        return vec![true];
    }
    let Some((def, group)) = defs.load(&defs.declaration(ty).unwrap_or(*ty)) else {
        return Vec::new();
    };
    let constructors: Vec<Term> = match &def.body {
        Body::Constructors(cs) => cs.iter().map(|c| c.ty.clone()).collect(),
        _ => def.struct_constructor(*ty).into_iter().collect(),
    };
    if constructors.is_empty() && def.kind != Kind::Data {
        return Vec::new();
    }
    let mut kept = vec![true; def.type_parameters().len()];
    for c in &constructors {
        let args = match constructed(defs, c, &group) {
            Ty::Applied { args, .. } => args,
            _ => Vec::new(),
        };
        for (i, k) in kept.iter_mut().enumerate() {
            *k &= args.get(i).is_some_and(Ty::exact);
        }
    }
    kept
}

/// The type of what a constructor of type `ty` makes, as its value says it.
/// `Param(i)` is what the value has as its field `i`.
pub fn constructed(defs: &dyn Definitions, ty: &Term, group: &[Digest]) -> Ty {
    let mut fields = Vec::new();
    let mut result = ty;
    while let Term::Pi {
        binder,
        domain,
        codomain,
    } = result
    {
        fields.push(binder.usage != Usage::Zero && is_sort(domain));
        result = codomain;
    }
    let var = |i: u32| {
        let p = fields.len().checked_sub(i as usize + 1)?;
        fields[p].then_some(p as u32)
    };
    let mut r = Reader::new(defs);
    r.lenient = true;
    let t = r.read(result, group, Some(&var), 0);
    t.unwrap_or(Ty::Unknown)
}

/// Which parameter a variable is.
type Vars<'a> = Option<&'a dyn Fn(u32) -> Option<u32>>;

/// Arguments that a type is applied to, and what their variables and group
/// members are.
type Given<'a> = (Vec<Term>, Vec<Digest>, Vars<'a>);

/// Reads types from terms.
struct Reader<'d> {
    defs: &'d dyn Definitions,
    /// Whether an argument that cannot be read is `Unknown`.
    lenient: bool,
    /// How many more names it looks at: a shorthand can stand for a type many
    /// times its size.
    fuel: usize,
}

const COMPUTED: &str = "a type that is computed";

impl<'d> Reader<'d> {
    fn new(defs: &'d dyn Definitions) -> Self {
        Reader {
            defs,
            lenient: false,
            fuel: 1000,
        }
    }

    /// A type goes through the shorthands (`const Number::Type = Float64`).
    fn read(&mut self, t: &Term, group: &[Digest], vars: Vars, depth: usize) -> Result<Ty, Unseen> {
        if depth > MAX_ARGUMENTS {
            return Err("a type that is nested too deep".into());
        }
        let mut at = (t.clone(), group.to_vec(), vars);
        // The last arguments first.
        let mut given: Vec<Given> = Vec::new();
        let name = loop {
            self.fuel = self.fuel.checked_sub(1).ok_or("a type that is too large")?;
            let (t, group, vars) = at;
            let id = match &t {
                Term::App(head, args) => {
                    given.push((args.clone(), group.clone(), vars));
                    at = ((**head).clone(), group, vars);
                    continue;
                }
                Term::Var(i) if given.is_empty() => {
                    let p = vars.and_then(|f| f(*i)).ok_or(COMPUTED)?;
                    return Ok(Ty::Param(p));
                }
                Term::Type(_) if given.is_empty() => return Ok(Ty::types()),
                Term::Pi { .. } => return Err("a function type".into()),
                Term::Nominal(id) if *id == builtin("Any") => return Ok(Ty::Any),
                Term::Nominal(id) => {
                    let layout = || self.defs.declaration(id).and_then(|d| self.defs.load(&d));
                    if !is_builtin_type(id)
                        && !layout()
                            .is_some_and(|(d, _)| matches!(d.kind, Kind::Layout | Kind::Abstract))
                    {
                        return Err("a type without a layout".into());
                    }
                    break *id;
                }
                Term::Ref(d) => *d,
                Term::Member(k) => *group.get(*k as usize).ok_or("a type that does not exist")?,
                _ => return Err(COMPUTED.into()),
            };
            let (def, group) = self
                .defs
                .load(&id)
                .ok_or("a type that is not in the store")?;
            match (def.kind, def.body) {
                (Kind::Data, _) => break id,
                (Kind::Constant, Body::Term(t)) => at = (t, group, None),
                _ => return Err(COMPUTED.into()),
            }
        };
        let mut args = Vec::new();
        for (terms, group, vars) in given.into_iter().rev() {
            for t in &terms {
                args.push(match self.read(t, &group, vars, depth + 1) {
                    Err(_) if self.lenient => Ty::Unknown,
                    t => t?,
                });
            }
        }
        if args.is_empty() {
            return Ok(Ty::values_of(&name));
        }
        Ok(Ty::Applied {
            name: name.to_hex(),
            args,
        })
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
