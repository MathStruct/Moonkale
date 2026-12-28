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
        }
    }

    /// True when the type contains no variable, no unknown and no partly known name,
    /// so that structural equality is type equality.
    pub fn ground(&self) -> bool {
        match self {
            Ty::Any | Ty::Bottom => true,
            Ty::Unknown | Ty::Var(_) | Ty::Param(_) | Ty::Within(_) => false,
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
            (Tuple(xs), Tuple(ys)) => {
                self.tuple_overlap(xs, ys)
                    && (!xs.iter().chain(ys).any(Ty::is_applied) || self.meet(xs, ys).is_some())
            }
            (Param(_) | Within(_), _) | (_, Param(_) | Within(_)) => true,
            (Applied { name: x, .. }, Applied { name: y, .. }) if x == y => {
                let one = std::slice::from_ref;
                self.meet(one(a), one(b)).is_some()
            }
            (Applied { name, .. }, _) => self.overlap(&Ty::concrete(name), b),
            (_, Applied { name, .. }) => self.overlap(a, &Ty::concrete(name)),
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
            (Tuple(xs), Tuple(ys)) if xs.iter().chain(ys).any(Ty::is_applied) => {
                let mut m = Match::default();
                let pairs = || xs.iter().zip(ys);
                xs.len() == ys.len()
                    && pairs().all(|(x, y)| match (x, y) {
                        (_, Any | Within(_)) => true,
                        (Any | Unknown, _) => false,
                        (_, Param(_)) => m.within(x, y),
                        (Applied { name: n, .. }, Applied { name, .. }) if n == name => {
                            m.within(x, y)
                        }
                        _ => self.subtype(x, y),
                    })
                    // Now the parameters are found.
                    && pairs().all(|(x, y)| match y {
                        Within(k) => m.takes(*k, x),
                        _ => true,
                    })
            }
            (Applied { name, .. }, Named { .. }) => self.subtype(&Ty::concrete(name), b),
            (Applied { .. }, Applied { .. }) => Match::default().within(a, b),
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

/// How much work two signatures may take. They are data from any client, and
/// a parameter can stand for a type that holds it again.
const FUEL: usize = 10_000;

impl Ty {
    fn is_applied(&self) -> bool {
        matches!(self, Ty::Applied { .. } | Ty::Param(_) | Ty::Within(_))
    }

    /// Whether it says the whole type of a value, given its parameters. One
    /// function's type is not another's, and a run does not know them.
    fn exact(&self) -> bool {
        match self {
            Ty::Unknown | Ty::Within(_) => false,
            Ty::Named { name, .. } => name != FUNCTION,
            Ty::Applied { args, .. } => args.iter().all(Ty::exact),
            _ => true,
        }
    }

    /// Its parameters, renamed.
    fn renamed(&self, to: &mut dyn FnMut(u32) -> Ty) -> Ty {
        match self {
            Ty::Param(k) => to(*k),
            Ty::Applied { name, args } => Ty::Applied {
                name: name.clone(),
                args: args.iter().map(|x| x.renamed(to)).collect(),
            },
            t => t.clone(),
        }
    }

    fn count_params(&self, uses: &mut HashMap<u32, usize>) {
        match self {
            Ty::Param(k) => *uses.entry(*k).or_default() += 1,
            Ty::Applied { args, .. } => args.iter().for_each(|x| x.count_params(uses)),
            _ => {}
        }
    }
}

/// One way to write a list of parameter types. A type parameter that is named
/// once says nothing. One that is named inside a type is that type, and a value
/// of it is within it; one that is named for values alone is the type of each.
/// They are numbered as they come.
fn canonical_params(types: Vec<Ty>) -> Vec<Ty> {
    let (mut inside, mut values) = (HashMap::new(), HashMap::new());
    for t in &types {
        match t {
            Ty::Param(k) | Ty::Within(k) => *values.entry(*k).or_default() += 1,
            t => t.count_params(&mut inside),
        }
    }
    let count = |uses: &HashMap<u32, usize>, k: u32| uses.get(&k).copied().unwrap_or(0);
    let mut numbers: HashMap<u32, u32> = HashMap::new();
    let mut number = |k: u32| {
        let next = numbers.len() as u32;
        *numbers.entry(k).or_insert(next)
    };
    let one = |t: Ty| match t {
        Ty::Param(k) | Ty::Within(k) if count(&inside, k) > 0 => Ty::Within(number(k)),
        Ty::Param(k) if count(&values, k) > 1 => Ty::Param(number(k)),
        Ty::Param(_) | Ty::Within(_) => Ty::Any,
        t => t.renamed(&mut |k| match count(&inside, k) + count(&values, k) {
            1 => Ty::Unknown,
            _ => Ty::Param(number(k)),
        }),
    };
    types.into_iter().map(one).collect()
}

/// Finds what two types with parameters have in common. Out of fuel it says
/// that there is something.
#[derive(Default)]
struct Merge {
    names: HashMap<(u32, u32), u32>,
    params: HashMap<u32, Ty>,
    used: usize,
}

impl Merge {
    /// `t` with parameters of its own: `side` tells the two signatures apart.
    /// What is not said becomes one too, so that it stays the same type
    /// wherever it ends up.
    fn own(&mut self, t: &Ty, side: u32) -> Ty {
        match t {
            Ty::Param(k) => {
                let next = self.names.len() as u32;
                Ty::Param(*self.names.entry((side, *k)).or_insert(next))
            }
            Ty::Applied { name, args } => {
                let args = args.iter().map(|x| match x {
                    Ty::Unknown => self.own(&Ty::Param(self.names.len() as u32), 2),
                    x => self.own(x, side),
                });
                Ty::Applied {
                    name: name.clone(),
                    args: args.collect(),
                }
            }
            t => t.clone(),
        }
    }

    /// The type that a value is within, as [`Merge::own`] names it.
    fn above(&mut self, t: &Ty, side: u32) -> Option<u32> {
        match t {
            Ty::Within(k) => match self.own(&Ty::Param(*k), side) {
                Ty::Param(k) => Some(k),
                _ => None,
            },
            _ => None,
        }
    }

    fn spent(&mut self, depth: usize) -> bool {
        self.used += 1;
        self.used > FUEL || depth > 2 * MAX_DEPTH
    }

    /// The parameter that `k` was found to be.
    fn root(&self, mut k: u32) -> u32 {
        while let Some(Ty::Param(next)) = self.params.get(&k) {
            k = *next;
        }
        k
    }

    fn both(&mut self, a: &Ty, b: &Ty, depth: usize) -> Option<Ty> {
        if self.spent(depth) {
            return Some(Ty::Unknown);
        }
        Some(match (a, b) {
            (Ty::Unknown, t) | (t, Ty::Unknown) => t.clone(),
            (Ty::Param(i), Ty::Param(j)) => {
                let (i, j) = (self.root(*i), self.root(*j));
                if i != j {
                    let with = self.params.insert(j, Ty::Param(i));
                    if let Some(t) = with {
                        self.is(i, &t, depth)?;
                    }
                }
                Ty::Param(i)
            }
            (Ty::Param(k), t) | (t, Ty::Param(k)) => {
                let k = self.root(*k);
                self.is(k, t, depth)?;
                Ty::Param(k)
            }
            (Ty::Applied { name, args }, Ty::Applied { name: n, args: ys }) => {
                if name != n || args.len() != ys.len() {
                    return None;
                }
                let args = args.iter().zip(ys);
                Ty::Applied {
                    name: name.clone(),
                    args: args
                        .map(|(x, y)| self.both(x, y, depth + 1))
                        .collect::<Option<_>>()?,
                }
            }
            (t @ Ty::Applied { name, .. }, Ty::Named { name: n, .. })
            | (Ty::Named { name: n, .. }, t @ Ty::Applied { name, .. }) => {
                return (name == n).then(|| t.clone());
            }
            (a, b) => return (a == b).then(|| a.clone()),
        })
    }

    /// The parameter `k`, which is no other's name, is `t` too.
    fn is(&mut self, k: u32, t: &Ty, depth: usize) -> Option<()> {
        if !t.exact() && matches!(t, Ty::Named { .. }) {
            return Some(());
        }
        let now = match self.params.get(&k).cloned() {
            Some(old) => self.both(&old, t, depth + 1)?,
            None => t.clone(),
        };
        // Comparing the two may have given `k` another name.
        let k = self.root(k);
        if now != Ty::Param(k) {
            self.params.insert(k, now);
        }
        Some(())
    }

    fn resolve(&mut self, t: &Ty, depth: usize) -> Ty {
        if self.spent(depth) {
            return Ty::Unknown;
        }
        match t {
            Ty::Param(k) => {
                let k = self.root(*k);
                match self.params.get(&k).cloned() {
                    Some(t) => self.resolve(&t, depth + 1),
                    None => Ty::Param(k),
                }
            }
            Ty::Applied { name, args } => Ty::Applied {
                name: name.clone(),
                args: args.iter().map(|x| self.resolve(x, depth + 1)).collect(),
            },
            t => t.clone(),
        }
    }
}

/// Whether one type is within another, whose parameters are found on the way.
#[derive(Default)]
struct Match {
    params: HashMap<u32, Ty>,
}

impl Match {
    /// Whether a value of type `t` is within the parameter `k`. No type is
    /// within another yet, but for `Any`.
    fn takes(&self, k: u32, t: &Ty) -> bool {
        match (self.params.get(&k), t) {
            (Some(Ty::Any), _) => true,
            (Some(Ty::Param(k)), Ty::Within(j)) => k == j,
            (Some(ty), t) => ty == t,
            (None, _) => false,
        }
    }

    /// True only when sure. `a`'s own parameters stand for themselves.
    fn within(&mut self, a: &Ty, b: &Ty) -> bool {
        match (a, b) {
            (_, Ty::Unknown) => true,
            (Ty::Unknown, _) => false,
            (_, Ty::Param(k)) => {
                a.exact()
                    && match self.params.get(k) {
                        Some(t) => t == a,
                        None => {
                            self.params.insert(*k, a.clone());
                            true
                        }
                    }
            }
            (Ty::Applied { name, args }, Ty::Applied { name: n, args: ys }) => {
                let mut pairs = args.iter().zip(ys);
                name == n && args.len() == ys.len() && pairs.all(|(x, y)| self.within(x, y))
            }
            (Ty::Applied { name, .. }, Ty::Named { name: n, .. }) => name == n,
            (a, b) => a == b,
        }
    }
}

impl Lattice {
    /// What two methods' parameters both take, written as [`method_type`]
    /// writes it; `None` when there is nothing. It is too wide where one asks
    /// for a type and the other for a value within a parameter that stays
    /// open: that is this type or `Any`, which no signature says.
    pub fn meet(&self, a: &[Ty], b: &[Ty]) -> Option<Vec<Ty>> {
        if a.len() != b.len() {
            return None;
        }
        let mut m = Merge::default();
        let mut both = Vec::new();
        // Which value is within which parameter.
        let mut above: Vec<(usize, u32)> = Vec::new();
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            let mut value = |t: &Ty, side| match m.above(t, side) {
                Some(k) => {
                    above.push((i, k));
                    Ty::Any
                }
                None => m.own(t, side),
            };
            both.push(match (value(x, 0), value(y, 1)) {
                (Ty::Any | Ty::Unknown, t) | (t, Ty::Any | Ty::Unknown) => t,
                (x, y) if x.is_applied() || y.is_applied() => m.both(&x, &y, 0)?,
                (x, y) if self.subtype(&x, &y) => x,
                (x, y) if self.subtype(&y, &x) => y,
                (x, y) => self.overlap(&x, &y).then_some(x)?,
            });
        }
        // A parameter that is found says what its values are, and that can
        // say what another parameter is.
        loop {
            let before = above.len();
            for (i, k) in std::mem::take(&mut above) {
                match m.resolve(&Ty::Param(k), 0) {
                    Ty::Param(k) => above.push((i, k)),
                    Ty::Any | Ty::Unknown => {}
                    t if both[i] == Ty::Any => both[i] = t,
                    t => both[i] = m.both(&both[i], &t, 0)?,
                }
            }
            if above.len() == before {
                break;
            }
        }
        for (i, k) in above {
            if both[i] == Ty::Any {
                both[i] = Ty::Within(k);
            }
        }
        let both = both.iter().map(|t| m.resolve(t, 0)).collect();
        Some(canonical_params(both))
    }

    /// Whether some call may fit two methods of `table`, `a` and `b`, with
    /// neither more specific and no third that takes these calls.
    pub fn ambiguous<'a>(
        &self,
        a: &[Ty],
        b: &[Ty],
        table: impl IntoIterator<Item = &'a [Ty]>,
    ) -> bool {
        let Some(both) = self.meet(a, b) else {
            return false;
        };
        let tuple = |t: &[Ty]| Ty::Tuple(t.to_vec());
        let (ta, tb) = (tuple(a), tuple(b));
        // `meet` may be too wide, so `both == a` does not say this.
        if strictly(self, &ta, &tb) || strictly(self, &tb, &ta) {
            return false;
        }
        let third = tuple(&both);
        let decides = strictly(self, &third, &ta) && strictly(self, &third, &tb);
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

    /// The names of the types that the parameters of a signature have; not
    /// those of type arguments, which are compared by name alone.
    pub fn parameter_names(&self) -> Vec<&str> {
        let Ty::Tuple(xs) = self else {
            return Vec::new();
        };
        xs.iter()
            .filter_map(|x| match x {
                Ty::Named { name, .. } | Ty::Applied { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }
}

impl Lattice {
    /// Says of every named type in `ty` that it is concrete, as all of
    /// sophialang's types are until B-115.
    pub fn insert_concrete(&mut self, ty: &Ty) {
        for name in ty.parameter_names() {
            self.insert(name, false, Vec::new());
        }
    }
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
pub fn table_faults(table: &[MethodType]) -> Vec<Fault> {
    fn params(m: &MethodType) -> Option<&[Ty]> {
        match (&m.unseen, &m.ty) {
            (None, Ty::Tuple(p)) => Some(p),
            _ => None,
        }
    }
    let signatures = || table.iter().filter_map(params);
    // Every type is concrete (B-115).
    let mut lattice = Lattice::default();
    for m in table.iter().filter(|m| params(m).is_some()) {
        lattice.insert_concrete(&m.ty);
    }
    let mut faults = Vec::new();
    let mut seen: Vec<(usize, &[Ty])> = Vec::new();
    for (i, m) in table.iter().enumerate() {
        if let Some(u) = &m.unseen {
            faults.push(Fault::Unseen(i, *u));
            continue;
        }
        let Some(a) = params(m) else { continue };
        for (first, b) in &seen {
            if lattice.ambiguous(a, b, signatures()) {
                faults.push(Fault::Ambiguous(i, *first));
            }
        }
        seen.push((i, a));
    }
    faults
}

/// What `u` says of a method, for a message. `erased_by` is the name of the
/// type whose constructors would have to keep the argument, if there is one.
pub fn unseen_message(u: &Unseen, erased_by: Option<&str>) -> String {
    let keep = erased_by.map(|name| {
        format!(
            " (`{name}` keeps it when each of its constructors takes it as `(A::Type)` instead of `{{A::Type}}`)"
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
        if matches!(domain, Term::Type(_)) {
            return Ok(Ty::types());
        }
        if binder.usage == Usage::Zero {
            return Err("an erased parameter that is no type".into());
        }
        let var = |i: u32| {
            let p = k.checked_sub(i as usize + 1)?;
            matches!(params[p].1, Term::Type(_)).then_some(p as u32)
        };
        Reader::new(defs).read(domain, group, Some(&var), 0)
    };
    let types: Vec<Result<Ty, Unseen>> = (0..params.len()).map(read).collect();
    let mut uses = HashMap::new();
    types
        .iter()
        .flatten()
        .for_each(|t| t.count_params(&mut uses));
    let mut unseen = None;
    let mut shown = Vec::new();
    for t in types {
        let t = t.and_then(|t| {
            let Ty::Applied { name, args } = &t else {
                return Ok(t);
            };
            // One that is named nowhere else asks for nothing.
            let free = |x: &Ty| matches!(x, Ty::Param(k) if uses[k] == 1);
            if args.iter().all(free) {
                return Ok(t);
            }
            let id = name.parse().ok();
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
        });
        shown.push(t.unwrap_or_else(|why| {
            unseen.get_or_insert(why);
            Ty::Unknown
        }));
    }
    MethodType {
        ty: Ty::Tuple(canonical_params(shown)),
        unseen,
    }
}

/// Which type arguments a value of the type says. A `data` keeps one when
/// each of its constructors has it: as a parameter `(A::Type)`, which it
/// keeps while the program runs, or written out, as `Array(Int64)`.
pub fn keeps(defs: &dyn Definitions, ty: &Digest) -> Vec<bool> {
    let Some((def, group)) = defs.load(ty) else {
        return Vec::new();
    };
    let Body::Constructors(cs) = &def.body else {
        return Vec::new();
    };
    let mut takes = 0;
    let mut t = def.ty.as_ref();
    while let Some(Term::Pi { codomain, .. }) = t {
        takes += 1;
        t = Some(codomain);
    }
    let mut kept = vec![true; takes];
    for c in cs {
        let args = match constructed(defs, &c.ty, &group) {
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
        fields.push(binder.usage != Usage::Zero && matches!(**domain, Term::Type(_)));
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
                        && !layout().is_some_and(|(d, _)| d.kind == Kind::Layout)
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

    /// Types with arguments and parameters, against every pair of types from
    /// a small world.
    mod applied {
        use proptest::prelude::*;

        use super::super::*;

        fn id(n: usize) -> Digest {
            Digest::of(&n.to_le_bytes())
        }

        fn n(name: &str) -> Ty {
            Ty::concrete(name)
        }

        fn app(name: &str, args: Vec<Ty>) -> Ty {
            Ty::Applied {
                name: name.into(),
                args,
            }
        }

        /// `X`, `Y`, `L(_)`, `P(_, _)`, nested once, also of `Any`.
        fn world() -> Vec<Ty> {
            let flat = vec![n("X"), n("Y"), Ty::Any, app("L", vec![n("X")])];
            let mut all = vec![n("X"), n("Y")];
            for a in &flat {
                all.push(app("L", vec![a.clone()]));
                for b in &flat {
                    all.push(app("P", vec![a.clone(), b.clone()]));
                }
            }
            all
        }

        /// Whether `t` is `p`, with this meaning of the parameters.
        fn is(t: &Ty, p: &Ty, params: &mut HashMap<u32, Ty>) -> bool {
            match (t, p) {
                (_, Ty::Unknown) => true,
                (_, Ty::Param(k)) => params.entry(*k).or_insert(t.clone()) == t,
                (Ty::Applied { name, args }, Ty::Applied { name: n, args: ps }) => {
                    name == n && args.iter().zip(ps).all(|(t, p)| is(t, p, params))
                }
                (Ty::Applied { name, .. }, Ty::Named { name: n, .. }) => name == n,
                (t, p) => t == p,
            }
        }

        fn takes(m: &[Ty], call: &[&Ty]) -> bool {
            let mut params = HashMap::new();
            let pairs = || m.iter().zip(call);
            pairs().all(|(p, t)| matches!(p, Ty::Any | Ty::Within(_)) || is(t, p, &mut params))
                && pairs().all(|(p, t)| match p {
                    Ty::Within(k) => params[k] == Ty::Any || params[k] == **t,
                    _ => true,
                })
        }

        fn pattern() -> impl Strategy<Value = Ty> {
            let leaf = prop_oneof![
                Just(n("X")),
                Just(n("Y")),
                Just(Ty::Any),
                Just(Ty::Unknown),
                (0..2u32).prop_map(Ty::Param),
            ];
            leaf.prop_recursive(2, 6, 2, |inner| {
                prop_oneof![
                    inner.clone().prop_map(|a| app("L", vec![a])),
                    (inner.clone(), inner).prop_map(|(a, b)| app("P", vec![a, b])),
                ]
            })
        }

        fn method() -> impl Strategy<Value = Vec<Ty>> {
            let one = prop_oneof![
                1 => Just(Ty::Any),
                5 => pattern().prop_map(|t| if t == Ty::Unknown { Ty::Any } else { t }),
            ];
            prop::collection::vec(one, 2).prop_map(canonical_params)
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(4000))]
            #[test]
            fn signatures_agree_with_a_count(a in method(), b in method()) {
                let mut l = Lattice::default();
                ["X", "Y", "L", "P"].iter().for_each(|n| l.insert(n, false, Vec::new()));
                let (ta, tb) = (Ty::Tuple(a.clone()), Ty::Tuple(b.clone()));
                let back = Ty::from_tokens(&ta.tokens().iter().map(|t| &**t).collect::<Vec<_>>());
                prop_assert_eq!(back.unwrap(), ta.clone());

                let both = l.meet(&a, &b);
                prop_assert_eq!(l.overlap(&ta, &tb), both.is_some());
                let within = l.subtype(&ta, &tb);
                if within {
                    prop_assert_eq!(both.as_ref(), Some(&a));
                }
                let known = !matches!(&both, Some(m) if *m == a) || within;
                // Where `meet` says that it is too wide.
                let wide = a.iter().zip(&b).any(|p| match p {
                    (Ty::Within(_), t) | (t, Ty::Within(_)) => *t != Ty::Any,
                    _ => false,
                });
                prop_assert!(wide || known);
                let undecided = l.ambiguous(&a, &b, [&a[..], &b[..]]);
                let world = world();
                for x in &world {
                    for y in &world {
                        let call = [x, y];
                        let (in_a, in_b) = (takes(&a, &call), takes(&b, &call));
                        prop_assert!(!(within && in_a && !in_b), "{x:?} {y:?}");
                        let in_both = both.as_ref().is_some_and(|m| takes(m, &call));
                        prop_assert!(in_both || !(in_a && in_b), "{x:?} {y:?}");
                        if in_a && in_b && !undecided {
                            let c = Ty::Tuple(vec![x.clone(), y.clone()]);
                            let table = [(id(1), Some(&ta)), (id(2), Some(&tb))];
                            prop_assert_eq!(reaches(&l, &c, false, &table).len(), 1);
                        }
                        prop_assert!(wide || !in_both || in_a && in_b, "{x:?} {y:?}");
                        let c = Ty::Tuple(vec![x.clone(), y.clone()]);
                        prop_assert_eq!(l.subtype(&c, &ta), in_a);
                        prop_assert_eq!(l.overlap(&c, &ta), in_a);
                    }
                }
            }
        }

        /// A parameter that would have to hold itself ends.
        #[test]
        fn a_type_within_itself_ends() {
            let l = Lattice::default();
            let p = |k| Ty::Param(k);
            let a = [p(0), p(0)];
            let b = [
                app("P", vec![p(1), p(0)]),
                app("P", vec![p(0), app("L", vec![p(1)])]),
            ];
            l.meet(&a, &b);
            let mut deep = vec![p(0), p(0)];
            for _ in 0..40 {
                deep = vec![app("P", vec![deep[0].clone(), p(1)]), p(0)];
            }
            l.meet(&deep, &b);
        }
    }
}
