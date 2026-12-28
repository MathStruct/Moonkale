//! What two sophialang signatures have in common, and whether one is within
//! the other: types with one parent each, exact type arguments, and type
//! parameters with bounds. See `methods.md`.
//!
//! Each parameter of a method is a variable for the type of the value given
//! to it. `x::Shape` is a variable below `Shape`, `x::T, y::T` is one variable
//! twice, and `x::T` beside `xs::Array(T)` is a variable below `T`.

use std::collections::{HashMap, HashSet};

use crate::methods::{Ty, is_function};

/// What is known of a named type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    pub abstract_: bool,
    /// The type it is directly within; `Param(i)` is its own argument `i`.
    pub parent: Option<Ty>,
}

pub(crate) type Types = HashMap<String, Declared>;

/// What two signatures both take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meet {
    pub ty: Ty,
    /// Whether it may take more than they do: no signature says it exactly.
    pub wide: bool,
}

/// How much work two signatures may take. They are data from any client, and
/// a parameter can stand for a type that holds it again.
const FUEL: usize = 10_000;
const DEEPEST: usize = 128;

/// The parts of a signature: its parameters' types and the bounds of its
/// type parameters.
type Parts<'t> = (&'t [Ty], &'t [(u32, Ty)]);

fn parts(t: &Ty) -> Option<Parts<'_>> {
    match t {
        Ty::Tuple(xs) => Some((xs, &[])),
        Ty::Where { bounds, of } => match &**of {
            Ty::Tuple(xs) => Some((xs, bounds)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether this file's rule is for two types: one of them says what only
/// sophialang's types do, and neither what only Julia's do.
pub(crate) fn ours(types: &Types, a: &Ty, b: &Ty) -> bool {
    let (a, b) = (tuple(a), tuple(b));
    let (Some(a), Some(b)) = (parts(&a), parts(&b)) else {
        return false;
    };
    let new = |t: &Ty| match t {
        Ty::Applied { .. } | Ty::Param(_) | Ty::Within(_) => true,
        Ty::Named { name, .. } => types
            .get(name)
            .is_some_and(|d| d.abstract_ || d.parent.is_some()),
        _ => false,
    };
    let known = |t: &Ty| new(t) || matches!(t, Ty::Any | Ty::Unknown | Ty::Named { .. });
    let mut all = a.0.iter().chain(b.0);
    (!a.1.is_empty() || !b.1.is_empty() || all.clone().any(new)) && all.all(known)
}

/// The signature of one parameter, for a type that is none.
pub(crate) fn tuple(t: &Ty) -> Ty {
    match parts(t) {
        Some(_) => t.clone(),
        None => Ty::Tuple(vec![t.clone()]),
    }
}

/// `None` when no call fits both.
pub(crate) fn meet(types: &Types, a: &Ty, b: &Ty) -> Option<Meet> {
    let (xs, ys) = (parts(a)?.0, parts(b)?.0);
    if xs.len() != ys.len() {
        return None;
    }
    let mut s = Solver::new(types, false);
    let xs = s.enter(a, 0, false)?;
    let ys = s.enter(b, 1, false)?;
    for (x, y) in xs.iter().zip(&ys) {
        s.same(x, y)?;
    }
    s.settle()?;
    let ty = s.signature(xs);
    let blind = |t| parts(t).is_some_and(|p| p.0.contains(&Ty::Unknown));
    Some(Meet {
        ty,
        wide: s.unsure || blind(a) || blind(b),
    })
}

/// One way to write a signature.
pub(crate) fn canonical(types: &Types, t: &Ty) -> Option<Ty> {
    let any = vec![Ty::Any; parts(t)?.0.len()];
    let mut out = meet(types, t, &Ty::Tuple(any))?.ty;
    // One that a run cannot tell is not one that takes everything.
    let of = match &mut out {
        Ty::Where { of, .. } => &mut **of,
        t => t,
    };
    if let Ty::Tuple(xs) = of {
        for (x, was) in xs.iter_mut().zip(parts(t)?.0) {
            if *was == Ty::Unknown {
                *x = Ty::Unknown;
            }
        }
    }
    Some(out)
}

/// Whether every call that fits `a` fits `b`; true only when sure.
pub(crate) fn within(types: &Types, a: &Ty, b: &Ty) -> bool {
    let (Some(xs), Some(ys)) = (parts(a), parts(b)) else {
        return false;
    };
    // `Unknown` may ask for anything.
    if xs.0.len() != ys.0.len() || ys.0.contains(&Ty::Unknown) {
        return false;
    }
    let mut s = Solver::new(types, true);
    let mut check = || {
        let xs = s.enter(a, 0, true)?;
        let ys = s.enter(b, 1, false)?;
        for (x, y) in xs.iter().zip(&ys) {
            s.same(y, x)?;
        }
        s.settle()
    };
    check().is_some() && !s.unsure && s.todo.is_empty()
}

/// Whether a type is within a named one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rise {
    /// As this instance of it.
    To(Ty),
    No,
    /// A type on the way is not declared.
    Unsure,
}

/// [`Solver::lift`] for a type with its own arguments below `next`.
pub(crate) fn rise(types: &Types, t: &Ty, next: u32, name: &str) -> Rise {
    let mut s = Solver::new(types, true);
    s.next = next;
    s.lift(t, name)
}

struct Solver<'t> {
    types: &'t Types,
    /// `a` within `b`, for every meaning of `a`'s variables, and not whether
    /// they have something in common.
    all: bool,
    names: HashMap<(u32, u32), u32>,
    next: u32,
    /// What a variable was found to be.
    is: HashMap<u32, Ty>,
    /// The named type it is below.
    up: HashMap<u32, Ty>,
    /// The variables that stand for any type below their bounds.
    rigid: HashSet<u32>,
    /// Each type and the variable that it is below.
    todo: Vec<(Ty, u32)>,
    /// The same, given for rigid ones.
    given: Vec<(u32, u32)>,
    used: usize,
    depth: usize,
    unsure: bool,
}

fn name_of(t: &Ty) -> Option<&str> {
    match t {
        Ty::Named { name, .. } | Ty::Applied { name, .. } => Some(name),
        _ => None,
    }
}

impl<'t> Solver<'t> {
    fn new(types: &'t Types, all: bool) -> Self {
        Solver {
            types,
            all,
            names: HashMap::new(),
            next: 0,
            is: HashMap::new(),
            up: HashMap::new(),
            rigid: HashSet::new(),
            todo: Vec::new(),
            given: Vec::new(),
            used: 0,
            depth: 0,
            unsure: false,
        }
    }

    fn is_abstract(&self, name: &str) -> bool {
        is_function(name) || self.types.get(name).is_none_or(|d| d.abstract_)
    }

    fn fresh(&mut self, rigid: bool) -> u32 {
        let k = self.next;
        self.next += 1;
        if rigid {
            self.rigid.insert(k);
        }
        k
    }

    fn spent(&mut self) -> bool {
        self.used += 1;
        let spent = self.used > FUEL || self.depth > DEEPEST;
        self.unsure |= spent;
        spent
    }

    /// `t` with variables of its own; what is not said is one too.
    fn own(&mut self, t: &Ty, side: u32, rigid: bool) -> Ty {
        match t {
            Ty::Param(k) | Ty::Within(k) => {
                if let Some(v) = self.names.get(&(side, *k)) {
                    return Ty::Param(*v);
                }
                let v = self.fresh(rigid);
                self.names.insert((side, *k), v);
                Ty::Param(v)
            }
            Ty::Unknown => Ty::Param(self.fresh(rigid)),
            Ty::Applied { name, args } => Ty::Applied {
                name: name.clone(),
                args: args.iter().map(|x| self.own(x, side, rigid)).collect(),
            },
            t => t.clone(),
        }
    }

    /// The types of a signature's parameters.
    fn enter(&mut self, t: &Ty, side: u32, rigid: bool) -> Option<Vec<Ty>> {
        let (positions, bounds) = parts(t)?;
        for (k, b) in bounds {
            let v = self.own(&Ty::Param(*k), side, rigid);
            let b = self.own(b, side, rigid);
            self.bound(v, b, rigid)?;
        }
        // A type parameter that is named elsewhere than for values is not the
        // type of one of them: they are within it.
        let mut elsewhere = HashSet::new();
        for t in positions.iter().filter(|t| !matches!(t, Ty::Param(_))) {
            t.params(&mut |k| {
                elsewhere.insert(k);
            });
        }
        for (_, b) in bounds {
            b.params(&mut |k| {
                elsewhere.insert(k);
            });
        }
        let mut out = Vec::new();
        for p in positions {
            // Of a named type without its arguments a value may have any.
            let below = match p {
                Ty::Named { name, .. } => self.is_abstract(name) || self.all && !rigid,
                Ty::Applied { name, .. } => self.is_abstract(name),
                Ty::Within(_) => true,
                Ty::Param(k) => elsewhere.contains(k),
                _ => false,
            };
            let t = match p {
                Ty::Any => Ty::Param(self.fresh(rigid)),
                p => self.own(p, side, rigid),
            };
            out.push(if below {
                let v = Ty::Param(self.fresh(rigid));
                self.bound(v.clone(), t, rigid)?;
                v
            } else {
                t
            });
        }
        Some(out)
    }

    fn bound(&mut self, v: Ty, t: Ty, rigid: bool) -> Option<()> {
        match (rigid, v, t) {
            (true, Ty::Param(v), Ty::Param(t)) => self.given.push((v, t)),
            (true, Ty::Param(_), Ty::Any) => {}
            (true, Ty::Param(v), t) => {
                self.up.insert(v, t);
            }
            (_, v, t) => self.below(&v, &t)?,
        }
        Some(())
    }

    /// The type, or the variable that stands for it.
    fn walk(&self, t: &Ty) -> Ty {
        let mut t = t;
        while let Ty::Param(k) = t {
            match self.is.get(k) {
                Some(next) => t = next,
                None => break,
            }
        }
        t.clone()
    }

    /// The last variable on the way of [`Solver::walk`].
    fn last(&self, t: &Ty) -> Option<u32> {
        let mut last = None;
        let mut t = t;
        while let Ty::Param(k) = t {
            last = Some(*k);
            match self.is.get(k) {
                Some(next) => t = next,
                None => break,
            }
        }
        last
    }

    /// Both are one type.
    fn same(&mut self, a: &Ty, b: &Ty) -> Option<()> {
        self.depth += 1;
        let out = self.same_here(a, b);
        self.depth -= 1;
        out
    }

    /// `t` is within `u`.
    fn below(&mut self, t: &Ty, u: &Ty) -> Option<()> {
        self.depth += 1;
        let out = self.below_here(t, u);
        self.depth -= 1;
        out
    }

    fn same_here(&mut self, a: &Ty, b: &Ty) -> Option<()> {
        if self.spent() {
            return Some(());
        }
        let (x, y) = (self.walk(a), self.walk(b));
        match (&x, &y) {
            (Ty::Param(i), Ty::Param(j)) if i == j => Some(()),
            (Ty::Param(i), t) if !self.rigid.contains(i) => self.bind(*i, t),
            (t, Ty::Param(i)) if !self.rigid.contains(i) => self.bind(*i, t),
            (Ty::Applied { name, args }, Ty::Applied { name: n, args: ys }) => {
                if name != n || args.len() != ys.len() {
                    return None;
                }
                args.iter().zip(ys).try_for_each(|(x, y)| self.same(x, y))
            }
            (Ty::Applied { name, .. }, Ty::Named { name: n, .. })
            | (Ty::Named { name: n, .. }, Ty::Applied { name, .. }) => {
                if name != n || self.all {
                    return None;
                }
                // The one with arguments says more.
                let (said, other) = match x {
                    Ty::Named { .. } => (y, a),
                    _ => (x, b),
                };
                if let Some(k) = self.last(other) {
                    self.is.insert(k, said);
                }
                Some(())
            }
            (x, y) => (x == y).then_some(()),
        }
    }

    /// Whether a type has the variable in one of its arguments.
    fn holds(&mut self, t: &Ty, k: u32, depth: usize) -> bool {
        let Ty::Applied { args, .. } = t else {
            return false;
        };
        if self.spent() || depth > DEEPEST {
            self.unsure = true;
            return false;
        }
        args.iter().any(|x| {
            let x = self.walk(x);
            x == Ty::Param(k) || self.holds(&x, k, depth + 1)
        })
    }

    fn bind(&mut self, k: u32, t: &Ty) -> Option<()> {
        // No type is its own argument.
        if self.holds(t, k, 0) {
            return None;
        }
        self.is.insert(k, t.clone());
        match self.up.remove(&k) {
            Some(up) => self.below(t, &up),
            None => Some(()),
        }
    }

    /// `t` as an instance of the type `name`, going up.
    fn lift(&mut self, t: &Ty, name: &str) -> Rise {
        let mut t = t.clone();
        for _ in 0..DEEPEST {
            let Some(n) = name_of(&t) else {
                return Rise::No;
            };
            if n == name {
                return Rise::To(t);
            }
            if is_function(n) {
                return Rise::No;
            }
            let Some(d) = self.types.get(n) else {
                return Rise::Unsure;
            };
            let Some(parent) = d.parent.clone() else {
                return Rise::No;
            };
            let args: &[Ty] = match &t {
                Ty::Applied { args, .. } => args,
                _ => &[],
            };
            // An argument that is not said is one type, wherever it goes.
            let mut unsaid: HashMap<u32, Ty> = HashMap::new();
            let rises = parent.renamed(&mut |k| match args.get(k as usize) {
                Some(t) => t.clone(),
                None => {
                    let new = || Ty::Param(self.fresh(self.all));
                    unsaid.entry(k).or_insert_with(new).clone()
                }
            });
            t = rises;
        }
        Rise::Unsure
    }

    fn below_here(&mut self, t: &Ty, u: &Ty) -> Option<()> {
        if self.spent() {
            return Some(());
        }
        let (t, u) = (self.walk(t), self.walk(u));
        if t == u {
            return Some(());
        }
        match (&t, &u) {
            (_, Ty::Any) => Some(()),
            (Ty::Any, Ty::Param(k)) if !self.rigid.contains(k) => self.bind(*k, &Ty::Any),
            (_, Ty::Param(k)) if !self.rigid.contains(k) => {
                self.todo.push((t, *k));
                Some(())
            }
            (Ty::Param(i), _) if self.rigid.contains(i) => {
                let mut ups: Vec<Ty> = self.up.get(i).cloned().into_iter().collect();
                let given = self.given.iter().filter(|g| g.0 == *i);
                ups.extend(given.map(|g| Ty::Param(g.1)));
                // The first that can be within it is taken.
                let up = ups.iter().find(|up| self.may_rise(up, &u, 0))?.clone();
                self.below(&up, &u)
            }
            (_, Ty::Param(_)) => None,
            (Ty::Param(i), u) => {
                let name = name_of(u)?;
                if !self.is_abstract(name) && !matches!(u, Ty::Named { .. } if self.all) {
                    return self.bind(*i, u);
                }
                let Some(old) = self.up.get(i).cloned() else {
                    self.up.insert(*i, u.clone());
                    return Some(());
                };
                match self.lift(&old, name) {
                    Rise::To(x) => return self.instance(&x, u),
                    Rise::Unsure => self.unsure = true,
                    Rise::No => {}
                }
                match self.lift(u, name_of(&old)?) {
                    Rise::To(x) => {
                        self.up.insert(*i, u.clone());
                        self.instance(&x, &old)
                    }
                    Rise::Unsure => {
                        self.unsure = true;
                        Some(())
                    }
                    Rise::No => self.unsure.then_some(()),
                }
            }
            (Ty::Any, _) => None,
            (t, u) => match self.lift(t, name_of(u)?) {
                Rise::To(x) => self.instance(&x, u),
                Rise::Unsure => {
                    self.unsure = true;
                    Some(())
                }
                Rise::No => None,
            },
        }
    }

    /// Whether a bound of a rigid variable leads to `u`, by names alone.
    fn may_rise(&mut self, t: &Ty, u: &Ty, depth: usize) -> bool {
        if depth > DEEPEST || self.spent() {
            return false;
        }
        match self.walk(t) {
            t if t == *u => true,
            Ty::Param(i) => {
                let given: Vec<u32> = self
                    .given
                    .iter()
                    .filter(|g| g.0 == i)
                    .map(|g| g.1)
                    .collect();
                let up = self.up.get(&i).cloned();
                given
                    .iter()
                    .any(|g| self.may_rise(&Ty::Param(*g), u, depth + 1))
                    || up.is_some_and(|up| self.may_rise(&up, u, depth + 1))
            }
            t => name_of(u).is_some_and(|n| !matches!(self.lift(&t, n), Rise::No)),
        }
    }

    /// Two instances of one named type.
    fn instance(&mut self, t: &Ty, u: &Ty) -> Option<()> {
        match (t, u) {
            (_, Ty::Named { .. }) => Some(()),
            (Ty::Named { .. }, _) => {
                self.unsure = true;
                Some(())
            }
            _ => self.same(t, u),
        }
    }

    /// Follows what is found, until nothing more is.
    fn settle(&mut self) -> Option<()> {
        loop {
            let before = (self.is.len(), self.up.clone(), self.todo.len());
            for (t, k) in std::mem::take(&mut self.todo) {
                match self.walk(&Ty::Param(k)) {
                    Ty::Param(k) if self.walk(&t) == Ty::Param(k) => {}
                    Ty::Param(k) if !self.rigid.contains(&k) => {
                        let t = self.walk(&t);
                        if let Some(up) = self.up.get(&k).cloned() {
                            self.below(&t, &up)?;
                        }
                        if t == Ty::Any {
                            self.same(&Ty::Param(k), &t)?;
                        } else if !self.todo.contains(&(t.clone(), k)) {
                            self.todo.push((t, k));
                        }
                    }
                    u => self.below(&t, &u)?,
                }
            }
            if self.used > FUEL || before == (self.is.len(), self.up.clone(), self.todo.len()) {
                return Some(());
            }
        }
    }

    fn resolve(&mut self, t: &Ty, depth: usize) -> Ty {
        if self.spent() || depth > DEEPEST {
            self.unsure = true;
            return Ty::Unknown;
        }
        match self.walk(t) {
            Ty::Applied { name, args } => Ty::Applied {
                name,
                args: args.iter().map(|x| self.resolve(x, depth + 1)).collect(),
            },
            t => t,
        }
    }

    /// The signature that these parameters have now, in its one way to be
    /// written: a type parameter that is named once, without a bound, is not
    /// said, and the others are numbered as they come.
    fn signature(&mut self, positions: Vec<Ty>) -> Ty {
        let positions: Vec<Ty> = positions.iter().map(|t| self.resolve(t, 0)).collect();
        let ups: Vec<(u32, Ty)> = self.up.clone().into_iter().collect();
        let ups: HashMap<u32, Ty> = ups
            .into_iter()
            .map(|(k, t)| (k, self.resolve(&t, 0)))
            .collect();
        let mut above: HashMap<u32, Vec<u32>> = HashMap::new();
        for (t, k) in std::mem::take(&mut self.todo) {
            match (self.walk(&t), self.walk(&Ty::Param(k))) {
                (Ty::Param(t), Ty::Param(k)) => above.entry(t).or_default().push(k),
                // `T` is this type or one above it.
                _ => self.unsure = true,
            }
        }
        // The parameters inside types, and inside the bounds of these.
        let mut inside: Vec<u32> = Vec::new();
        let mut look: Vec<&Ty> = Vec::new();
        for t in &positions {
            match t {
                Ty::Param(v) => look.extend(ups.get(v)),
                t => look.push(t),
            }
        }
        while let Some(t) = look.pop() {
            t.params(&mut |k| {
                if !inside.contains(&k) {
                    inside.push(k);
                    look.extend(ups.get(&k));
                }
            });
        }
        let mut wide = false;
        let mut upper = |v: u32| -> Option<Ty> {
            let up = ups.get(&v);
            let mut ks = above
                .get(&v)
                .into_iter()
                .flatten()
                .filter(|k| inside.contains(k));
            let Some(k) = ks.next() else {
                return up.cloned();
            };
            wide |= ks.next().is_some();
            if up == ups.get(k) {
                return Some(Ty::Param(*k));
            }
            wide = true;
            up.cloned()
        };
        let mut bounds: HashMap<u32, Ty> = HashMap::new();
        let mut out = Vec::new();
        for t in &positions {
            out.push(match t {
                Ty::Unknown => Ty::Any,
                Ty::Param(v) if inside.contains(v) => Ty::Within(*v),
                Ty::Param(v) if positions.iter().filter(|u| *u == t).count() > 1 => {
                    bounds.extend(upper(*v).map(|b| (*v, b)));
                    t.clone()
                }
                Ty::Param(v) => match upper(*v) {
                    None => Ty::Any,
                    Some(Ty::Param(k)) => Ty::Within(k),
                    Some(t) => t,
                },
                t => t.clone(),
            });
        }
        for k in &inside {
            bounds.extend(upper(*k).map(|b| (*k, b)));
        }
        self.unsure |= wide;
        written(out, bounds)
    }
}

/// Leaves out what says nothing, and numbers the parameters.
fn written(mut positions: Vec<Ty>, mut bounds: HashMap<u32, Ty>) -> Ty {
    loop {
        let mut uses: HashMap<u32, usize> = HashMap::new();
        let mut reached: Vec<u32> = Vec::new();
        let mut at = 0;
        let mut count = |t: &Ty, reached: &mut Vec<u32>| {
            t.params(&mut |k| {
                *uses.entry(k).or_default() += 1;
                if !reached.contains(&k) {
                    reached.push(k);
                }
            });
        };
        positions.iter().for_each(|t| count(t, &mut reached));
        while let Some(k) = reached.get(at).copied() {
            bounds
                .get(&k)
                .into_iter()
                .for_each(|b| count(b, &mut reached));
            at += 1;
        }
        bounds.retain(|k, _| reached.contains(k));
        let free = |k: u32| uses[&k] == 1 && !bounds.contains_key(&k);
        if !reached.iter().any(|k| free(*k)) {
            let number = |k: u32| reached.iter().position(|r| *r == k).unwrap_or(0) as u32;
            let mut to = |k: u32| Ty::Param(number(k));
            let of = Ty::Tuple(positions.iter().map(|t| t.renamed(&mut to)).collect());
            let mut bounds: Vec<(u32, Ty)> = bounds
                .iter()
                .map(|(k, b)| (number(*k), b.renamed(&mut to)))
                .collect();
            bounds.sort_by_key(|b| b.0);
            return if bounds.is_empty() {
                of
            } else {
                let of = Box::new(of);
                Ty::Where { bounds, of }
            };
        }
        let said = |t: &Ty| match t {
            Ty::Param(k) | Ty::Within(k) if free(*k) => Ty::Any,
            t => t.renamed(&mut |k| if free(k) { Ty::Unknown } else { Ty::Param(k) }),
        };
        positions = positions.iter().map(said).collect();
        let kept = bounds.iter().map(|(k, b)| (*k, said(b)));
        bounds = kept.filter(|b| b.1 != Ty::Any).collect();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use proptest::prelude::*;

    use super::*;
    use crate::methods::{Lattice, reaches};
    use sophia_hash::Digest;

    fn n(name: &str) -> Ty {
        Ty::Named {
            name: name.into(),
            exact: Some(name.into()),
        }
    }

    fn app(name: &str, args: Vec<Ty>) -> Ty {
        Ty::Applied {
            name: name.into(),
            args,
        }
    }

    /// `X <: R <: S`, `Y <: S`, `Z`; `L(A) <: V(A)`, `M <: V(X)`, `P(_, _)`.
    const NAMES: [(&str, bool, usize); 9] = [
        ("S", true, 0),
        ("R", true, 0),
        ("X", false, 0),
        ("Y", false, 0),
        ("Z", false, 0),
        ("V", true, 1),
        ("L", false, 1),
        ("M", false, 0),
        ("P", false, 2),
    ];

    fn parent(t: &Ty) -> Option<Ty> {
        match t {
            Ty::Applied { name, args } if name == "L" => Some(app("V", args.clone())),
            Ty::Named { name, .. } => match name.as_str() {
                "X" => Some(n("R")),
                "R" | "Y" => Some(n("S")),
                "M" => Some(app("V", vec![n("X")])),
                _ => None,
            },
            _ => None,
        }
    }

    fn lattice() -> Lattice {
        let mut l = Lattice::default();
        for (name, abstract_, args) in NAMES {
            let t = match args {
                0 => n(name),
                k => app(name, (0..k as u32).map(Ty::Param).collect()),
            };
            l.declare(name, abstract_, parent(&t));
        }
        l
    }

    /// Whether the type `t` is within `u`, both without parameters.
    fn under(t: &Ty, u: &Ty) -> bool {
        *u == Ty::Any || t == u || parent(t).is_some_and(|p| under(&p, u))
    }

    fn flat() -> Vec<Ty> {
        let names = ["S", "R", "X", "Y", "Z", "M"];
        let mut all = vec![Ty::Any];
        all.extend(names.map(n));
        all
    }

    /// What a type argument can be.
    fn arguments() -> Vec<Ty> {
        let mut all = flat();
        for a in [Ty::Any, n("R"), n("X"), n("Y")] {
            all.push(app("L", vec![a.clone()]));
            all.push(app("V", vec![a]));
        }
        all
    }

    /// What a value can be.
    fn values() -> Vec<Ty> {
        let mut all: Vec<Ty> = ["X", "Y", "Z", "M"].map(n).to_vec();
        all.extend(arguments().into_iter().map(|a| app("L", vec![a])));
        for a in [Ty::Any, n("X"), n("R")] {
            for b in [Ty::Any, n("X"), n("Y")] {
                all.push(app("P", vec![a.clone(), b]));
            }
        }
        all
    }

    /// Every way to fill in what is not said.
    fn filled(t: &Ty, params: &[Ty], out: &mut Vec<Ty>) {
        match t {
            Ty::Unknown => out.extend(arguments()),
            Ty::Param(k) | Ty::Within(k) => out.push(params[*k as usize].clone()),
            Ty::Applied { name, args } => {
                let mut all = vec![Vec::new()];
                for a in args {
                    let mut each = Vec::new();
                    filled(a, params, &mut each);
                    all = all
                        .iter()
                        .flat_map(|v| {
                            each.iter().map(move |e| {
                                let mut v: Vec<Ty> = v.clone();
                                v.push(e.clone());
                                v
                            })
                        })
                        .collect();
                }
                out.extend(all.into_iter().map(|args| app(name, args)));
            }
            t => out.push(t.clone()),
        }
    }

    /// The calls that fit a signature of two parameters, by trying every
    /// meaning of its type parameters.
    fn calls(sig: &Ty, values: &[Ty]) -> BTreeSet<(usize, usize)> {
        let (positions, bounds) = parts(sig).unwrap();
        let mut inside = BTreeSet::new();
        let mut see = |k: u32| {
            inside.insert(k);
        };
        let types = positions.iter().filter(|t| !matches!(t, Ty::Param(_)));
        types.for_each(|t| t.params(&mut see));
        bounds.iter().for_each(|(_, b)| b.params(&mut see));
        // One that is named nowhere can be its bound.
        let mut used = inside.clone();
        positions.iter().for_each(|t| {
            t.params(&mut |k| {
                used.insert(k);
            })
        });
        let mut named = bounds.iter().map(|b| b.0 as usize + 1).max().unwrap_or(0);
        let mut see = |k: u32| named = named.max(k as usize + 1);
        positions.iter().for_each(|t| t.params(&mut see));
        bounds.iter().for_each(|(_, b)| b.params(&mut see));
        // One that a value has is its type; the others are arguments.
        let mut domain = arguments();
        domain.extend(values.iter().cloned());
        domain.extend(arguments().into_iter().map(|a| app("V", vec![a])));
        domain.sort_by_key(|t| format!("{t:?}"));
        domain.dedup();
        let mut all: Vec<Vec<Ty>> = vec![Vec::new()];
        for _ in 0..named {
            all = all
                .iter()
                .flat_map(|v| {
                    domain.iter().map(move |t| {
                        let mut v = v.clone();
                        v.push(t.clone());
                        v
                    })
                })
                .collect();
        }
        let mut out = BTreeSet::new();
        for params in all {
            let fits = bounds.iter().filter(|b| used.contains(&b.0)).all(|(k, b)| {
                let mut bs = Vec::new();
                filled(b, &params, &mut bs);
                bs.iter().any(|b| under(&params[*k as usize], b))
            });
            if !fits {
                continue;
            }
            let takes = |p: &Ty| -> Vec<usize> {
                let mut ts = Vec::new();
                filled(p, &params, &mut ts);
                let exact = matches!(p, Ty::Param(k) if !inside.contains(k));
                let fit = |v: &Ty| ts.iter().any(|t| v == t || !exact && under(v, t));
                (0..values.len()).filter(|i| fit(&values[*i])).collect()
            };
            let (xs, ys) = (takes(&positions[0]), takes(&positions[1]));
            out.extend(xs.iter().flat_map(|x| ys.iter().map(move |y| (*x, *y))));
        }
        out
    }

    fn argument() -> impl Strategy<Value = Ty> {
        prop_oneof![
            3 => (0..2u32).prop_map(Ty::Param),
            2 => prop::sample::select(flat()),
            1 => Just(Ty::Unknown),
        ]
    }

    fn pattern() -> impl Strategy<Value = Ty> {
        let one = || {
            let parts = (prop::sample::select(vec!["L", "V"]), argument());
            parts.prop_map(|(f, a)| app(f, vec![a]))
        };
        prop_oneof![
            3 => argument().prop_map(|t| if t == Ty::Unknown { Ty::Any } else { t }),
            3 => one(),
            1 => (argument(), argument()).prop_map(|(a, b)| app("P", vec![a, b])),
            1 => one().prop_map(|a| app("L", vec![a])),
        ]
    }

    /// Two parameters, and the bounds of `T0` and of `T1`, which can name `T0`.
    #[derive(Debug, Clone)]
    struct Raw(Vec<Ty>, Ty, Ty);

    impl Raw {
        fn signature(&self) -> Ty {
            let bounds = [(0, self.1.clone()), (1, self.2.clone())];
            Ty::Where {
                bounds: bounds.into_iter().filter(|b| b.1 != Ty::Any).collect(),
                of: Box::new(Ty::Tuple(self.0.clone())),
            }
        }
    }

    fn bound() -> impl Strategy<Value = Ty> {
        prop::sample::select(vec![
            Ty::Any,
            Ty::Any,
            n("S"),
            n("R"),
            n("X"),
            n("M"),
            app("V", vec![Ty::Unknown]),
            app("V", vec![n("X")]),
            app("L", vec![Ty::Unknown]),
        ])
    }

    fn second() -> impl Strategy<Value = Ty> {
        prop_oneof![
            3 => bound(),
            1 => Just(Ty::Param(0)),
            1 => Just(app("V", vec![Ty::Param(0)])),
        ]
    }

    fn raw() -> impl Strategy<Value = Raw> {
        let positions = prop::collection::vec(pattern(), 2);
        (positions, bound(), second()).prop_map(|(p, a, b)| Raw(p, a, b))
    }

    /// Two signatures, the second often the first with one part changed: two
    /// at random have mostly nothing in common.
    fn pair() -> impl Strategy<Value = (Raw, Raw)> {
        (raw(), raw(), 0..5usize).prop_map(|(a, b, part)| {
            let mut near = a.clone();
            match part {
                0 | 1 => near.0[part] = b.0[part].clone(),
                2 => near.1 = b.1.clone(),
                3 => near.2 = b.2.clone(),
                _ => near = b,
            }
            (a, near)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(120))]
        #[test]
        fn signatures_agree_with_a_count((a, b) in pair()) {
            let l = lattice();
            let values = values();
            let (raw_a, raw_b) = (a.signature(), b.signature());
            let written = |t: &Ty| canonical(l.declared(), t);
            let (Some(a), Some(b)) = (written(&raw_a), written(&raw_b)) else {
                let fits = |t: &Ty| written(t).is_none() && !calls(t, &values).is_empty();
                prop_assert!(!fits(&raw_a) && !fits(&raw_b));
                return Ok(());
            };
            let back = Ty::from_tokens(&a.tokens().iter().map(|t| &**t).collect::<Vec<_>>());
            prop_assert_eq!(back.unwrap(), a.clone());
            prop_assert_eq!(canonical(l.declared(), &a).unwrap(), a.clone());

            let (in_a, in_b) = (calls(&a, &values), calls(&b, &values));
            prop_assert_eq!(&in_a, &calls(&raw_a, &values));
            let shared: BTreeSet<_> = in_a.intersection(&in_b).copied().collect();
            let both = l.meet(&a, &b);
            prop_assert!(l.overlap(&a, &b) == both.is_some());
            let in_both = both.as_ref().map(|m| calls(&m.ty, &values)).unwrap_or_default();
            prop_assert!(shared.is_subset(&in_both), "{both:?}");
            let wide = both.as_ref().is_some_and(|m| m.wide);
            prop_assert!(wide || in_both == shared, "{both:?}");
            if l.subtype(&a, &b) {
                prop_assert!(in_a.is_subset(&in_b));
            }
            prop_assert!(l.subtype(&a, &a));

            let clear = !l.ambiguous(&a, &b, [&a, &b]);
            for (i, x) in values.iter().enumerate() {
                for (j, y) in values.iter().enumerate() {
                    let c = Ty::Tuple(vec![x.clone(), y.clone()]);
                    let fits = in_a.contains(&(i, j));
                    prop_assert_eq!(l.subtype(&c, &a), fits, "{:?}", c);
                    prop_assert_eq!(l.overlap(&c, &a), fits, "{:?}", c);
                    if clear && shared.contains(&(i, j)) {
                        let ids = [Digest::of(b"a"), Digest::of(b"b")];
                        let table = [(ids[0], Some(&a)), (ids[1], Some(&b))];
                        prop_assert_eq!(reaches(&l, &c, false, &table).len(), 1);
                    }
                }
            }
        }
    }

    /// A parameter that would have to hold itself ends.
    #[test]
    fn a_type_within_itself_ends() {
        let l = lattice();
        let p = Ty::Param;
        let a = Ty::Tuple(vec![app("L", vec![p(0)]), app("L", vec![p(0)])]);
        let b = Ty::Tuple(vec![
            app("L", vec![app("P", vec![p(1), p(0)])]),
            app("L", vec![app("P", vec![p(0), app("L", vec![p(1)])])]),
        ]);
        l.meet(&a, &b);
        let mut deep = p(0);
        for _ in 0..40 {
            deep = app("P", vec![deep, p(1)]);
        }
        l.meet(&Ty::Tuple(vec![deep, p(0)]), &b);
        // Each is within the other's argument.
        let bounds = |k: u32| Ty::Where {
            bounds: vec![(k, app("V", vec![p(1 - k)]))],
            of: Box::new(Ty::Tuple(vec![app("L", vec![p(0)]), app("L", vec![p(1)])])),
        };
        l.meet(&bounds(0), &bounds(1));
    }
}
