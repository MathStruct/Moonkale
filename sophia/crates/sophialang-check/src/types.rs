//! Types as values: a term with an environment, looked at only as far as
//! needed. Comparing and showing them. See `sophialang_check.md`.

use std::collections::{BTreeSet, HashMap, HashSet};

use sophia_hash::Digest;
use sophialang_core::methods::{Lattice, Rise, Ty};
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::{ABSTRACT, BELOW, TYPES, is_builtin_type};
use sophialang_core::{Body, Definition, Definitions, Kind, Lit, Term, Usage};

use crate::code::{Code, Node, NodeId};

/// An environment: an index into `Types::envs`, or `NIL`.
pub(crate) type Env = u32;
pub(crate) const NIL: Env = u32::MAX;
/// The longest text of a type or a term in a message, in characters.
const SHOWN: usize = 160;

/// A term in an environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Clo {
    pub node: NodeId,
    pub env: Env,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Value {
    /// A variable without a value, by its number in `Types::locals`.
    Local(u32),
    Is(Clo),
}

#[derive(Debug, Clone, Copy)]
struct Bound {
    value: Value,
    /// Its type, when a value has one here.
    ty: Option<Clo>,
    next: Env,
}

#[derive(Debug)]
pub(crate) struct Local {
    pub name: String,
    pub ty: Option<Clo>,
    /// Whether a `match` is on it: in a case it stands for less.
    pub matched: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Head {
    Local(u32),
    Ref(Digest),
    Nominal(Digest),
    Con(Digest, u32),
    Pi(Clo),
    Lam(Clo),
    Type(u32),
    Prop,
    Lit(NodeId),
    /// It does not compute further here.
    Stuck(Clo),
    Unknown,
}

/// A term computed until its outermost form shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Whnf {
    pub head: Head,
    pub args: Vec<Clo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Same {
    Yes,
    No,
    /// Not without computing what this checker leaves alone.
    Unsure,
}

pub(crate) struct Types<'n> {
    pub code: Code,
    envs: Vec<Bound>,
    pub locals: Vec<Local>,
    /// The kinds of the definitions known so far.
    pub kinds: HashMap<Digest, Kind>,
    /// The nominal entities that are what they are: types and relations. A
    /// generic function is none, it computes.
    pub rigid: HashSet<Digest>,
    /// The bodies computed with, compiled. `None` where there is none.
    bodies: HashMap<Digest, Option<NodeId>>,
    /// The definitions whose body was read.
    pub unfolded: BTreeSet<Digest>,
    pub defs: &'n dyn Definitions,
    pub names: &'n dyn Fn(&Digest) -> String,
    /// Constructor names of a `data`.
    pub constructors: HashMap<Digest, Vec<String>>,
    /// The abstract types among `rigid`.
    abstracts: HashSet<Digest>,
    /// The parents of the types that `declared` names.
    lattice: Lattice,
    declared: HashSet<Digest>,
    /// The structs and abstract types whose parents were asked for.
    pub nominals: BTreeSet<Digest>,
    pub steps: u64,
    pub limit: u64,
}

impl<'n> Types<'n> {
    pub fn new(
        defs: &'n dyn Definitions,
        names: &'n dyn Fn(&Digest) -> String,
        limit: u64,
    ) -> Self {
        Types {
            code: Code::default(),
            envs: Vec::new(),
            locals: Vec::new(),
            kinds: HashMap::new(),
            rigid: TYPES.iter().chain([&BELOW]).map(|n| builtin(n)).collect(),
            abstracts: ABSTRACT
                .iter()
                .chain([&"Any"])
                .map(|n| builtin(n))
                .collect(),
            lattice: Lattice::default(),
            declared: HashSet::new(),
            nominals: BTreeSet::new(),
            bodies: HashMap::new(),
            unfolded: BTreeSet::new(),
            defs,
            names,
            constructors: HashMap::new(),
            steps: 0,
            limit,
        }
    }

    pub fn node(&self, n: NodeId) -> &Node {
        &self.code.nodes[n as usize]
    }

    /// A node outside every environment.
    pub fn closed(&mut self, node: Node) -> Clo {
        Clo {
            node: self.code.add(node),
            env: NIL,
        }
    }

    pub fn builtin(&mut self, name: &str) -> Clo {
        self.closed(Node::Nominal(builtin(name)))
    }

    /// Counts work. False when there was too much of it.
    pub fn tick(&mut self, n: usize) -> bool {
        self.steps += n as u64;
        self.steps <= self.limit
    }

    pub fn bind(&mut self, env: Env, value: Value, ty: Option<Clo>) -> Env {
        self.envs.push(Bound {
            value,
            ty,
            next: env,
        });
        (self.envs.len() - 1) as Env
    }

    /// A new variable without a value.
    pub fn local(&mut self, name: &str, ty: Option<Clo>) -> Value {
        self.locals.push(Local {
            name: name.into(),
            ty,
            matched: false,
        });
        Value::Local((self.locals.len() - 1) as u32)
    }

    /// A variable's value and type.
    pub fn var(&mut self, mut env: Env, i: u32) -> Option<(Value, Option<Clo>)> {
        self.tick(i as usize / 16);
        for _ in 0..i {
            env = self.envs.get(env as usize)?.next;
        }
        let b = self.envs.get(env as usize)?;
        Some(match b.value {
            Value::Local(l) => (b.value, self.locals[l as usize].ty),
            Value::Is(_) => (b.value, b.ty),
        })
    }

    /// Learns the kinds of what a term mentions, and nothing more of it.
    pub fn see_mentioned(&mut self, t: &Term, group: &[Digest]) {
        let mut refs = Vec::new();
        t.walk(&mut |t| match t {
            Term::Ref(d) => refs.push(*d),
            Term::Member(k) => refs.extend(group.get(*k as usize)),
            Term::Nominal(id)
                if !self.rigid.contains(id)
                    && let Some(d) = self.defs.declaration(id) =>
            {
                self.rigid.insert(*id);
                let found = self.defs.load(&d);
                if found.is_some_and(|(d, _)| d.kind == Kind::Abstract) {
                    self.abstracts.insert(*id);
                }
            }
            _ => {}
        });
        for d in refs {
            if !self.kinds.contains_key(&d)
                && let Some((def, _)) = self.defs.load(&d)
            {
                self.see(d, &def);
            }
        }
    }

    pub fn see(&mut self, d: Digest, def: &Definition) {
        self.kinds.insert(d, def.kind);
        if let Body::Constructors(cs) = &def.body {
            let names = cs.iter().map(|c| c.name.clone()).collect();
            self.constructors.insert(d, names);
        }
    }

    /// The body of a constant or a function.
    fn body(&mut self, d: Digest) -> Option<NodeId> {
        if let Some(b) = self.bodies.get(&d) {
            return *b;
        }
        let computes = matches!(
            self.kinds.get(&d),
            Some(Kind::Constant | Kind::Method) | None
        );
        let loaded = computes.then(|| self.defs.load(&d)).flatten();
        let body = loaded.and_then(|(def, group)| {
            let Body::Term(t) = &def.body else {
                return None;
            };
            self.see_mentioned(t, &group);
            let before = self.code.nodes.len();
            let node = self.code.compile(t, &group);
            self.tick(self.code.nodes.len() - before);
            Some(node)
        });
        if body.is_some() {
            self.unfolded.insert(d);
        }
        self.bodies.insert(d, body);
        body
    }

    /// Computes until the outermost form shows, through the bodies of
    /// constants and functions. A call that gets stuck in a `match` stays the
    /// call.
    pub fn whnf(&mut self, t: Clo) -> Whnf {
        self.compute(t, true)
    }

    fn compute(&mut self, t: Clo, unfold: bool) -> Whnf {
        let Clo { mut node, mut env } = t;
        // Arguments still to come, last first.
        let mut args: Vec<Clo> = Vec::new();
        // The `match`es whose value is being computed, with their arguments.
        let mut waiting: Vec<(Clo, Vec<Clo>)> = Vec::new();
        // The last call unfolded outside every `match`.
        let mut call: Option<Whnf> = None;
        let head = loop {
            if !self.tick(1) {
                waiting.clear();
                break Head::Unknown;
            }
            let at = Clo { node, env };
            let head = match &self.code.nodes[node as usize] {
                Node::Var(i) => match self.var(env, *i) {
                    Some((Value::Is(c), _)) => {
                        Clo { node, env } = c;
                        continue;
                    }
                    Some((Value::Local(l), _)) => Head::Local(l),
                    None => Head::Unknown,
                },
                Node::App { head, args: more } => {
                    self.steps += more.len() as u64;
                    args.extend(more.iter().rev().map(|a| Clo { node: *a, env }));
                    node = *head;
                    continue;
                }
                Node::Let { value, body, .. } => {
                    let (value, body) = (*value, *body);
                    env = self.bind(env, Value::Is(Clo { node: value, env }), None);
                    node = body;
                    continue;
                }
                Node::Lam { body, .. } => {
                    let body = *body;
                    match args.pop() {
                        Some(arg) => {
                            env = self.bind(env, Value::Is(arg), None);
                            node = body;
                            continue;
                        }
                        None => Head::Lam(at),
                    }
                }
                Node::Unsafe(t) => {
                    node = *t;
                    continue;
                }
                Node::Match { scrutinee, .. } => {
                    node = *scrutinee;
                    waiting.push((at, std::mem::take(&mut args)));
                    continue;
                }
                Node::Ref(d) => {
                    let d = *d;
                    match unfold.then(|| self.body(d)).flatten() {
                        Some(body) => {
                            if waiting.is_empty() {
                                self.steps += args.len() as u64;
                                call = Some(Whnf {
                                    head: Head::Ref(d),
                                    args: args.iter().rev().copied().collect(),
                                });
                            }
                            Clo { node, env } = Clo {
                                node: body,
                                env: NIL,
                            };
                            continue;
                        }
                        None => Head::Ref(d),
                    }
                }
                Node::Nominal(d) => Head::Nominal(*d),
                Node::Con { ty, index } => match self.head(*ty) {
                    Some(d) => Head::Con(d, *index),
                    None => Head::Stuck(at),
                },
                Node::Pi { .. } => Head::Pi(at),
                Node::Type(n) => Head::Type(*n),
                Node::Prop => Head::Prop,
                Node::Lit(_) => Head::Lit(node),
                Node::Unknown => Head::Unknown,
                Node::Prim(_) | Node::Hole(_) | Node::Unresolved(_) => Head::Stuck(at),
            };
            // The value of the innermost `match`, or the result.
            let Some((on, after)) = waiting.pop() else {
                break head;
            };
            match self.case(on, head, &args) {
                Some(body) => {
                    Clo { node, env } = body;
                    args = after;
                }
                None => {
                    let (on, after) = waiting.drain(..).next().unwrap_or((on, after));
                    args = after;
                    break Head::Stuck(on);
                }
            }
        };
        if matches!(head, Head::Stuck(_))
            && let Some(call) = call
        {
            return call;
        }
        args.reverse();
        Whnf { head, args }
    }

    /// The case that a value selects, with its fields bound. `args` are the
    /// value's arguments, last first.
    fn case(&mut self, on: Clo, value: Head, args: &[Clo]) -> Option<Clo> {
        let constructor = match value {
            Head::Con(_, index) => index,
            Head::Nominal(d) if self.rigid.contains(&d) && !args.is_empty() => 0,
            Head::Lit(n) => match self.node(n) {
                Node::Lit(Lit::Bool(b)) => *b as u32,
                _ => return None,
            },
            _ => return None,
        };
        self.steps += args.len() as u64;
        let Node::Match { cases, .. } = self.node(on.node) else {
            return None;
        };
        let case = cases.iter().find(|c| c.constructor == constructor)?;
        let (names, body) = (case.names.len(), case.body);
        if names != args.len() {
            return None;
        }
        let mut env = on.env;
        for a in args.iter().rev() {
            env = self.bind(env, Value::Is(*a), None);
        }
        Some(Clo { node: body, env })
    }

    /// The `data` or the nominal type a written type names.
    pub fn head(&self, mut node: NodeId) -> Option<Digest> {
        loop {
            match self.node(node) {
                Node::App { head, .. } => node = *head,
                Node::Ref(d) | Node::Nominal(d) => return Some(*d),
                _ => return None,
            }
        }
    }

    /// Whether another part of the program could make it something else.
    pub fn is_soft(&self, h: Head) -> bool {
        match h {
            Head::Local(l) => self.locals[l as usize].matched,
            Head::Ref(d) => matches!(
                self.kinds.get(&d),
                Some(Kind::Constant | Kind::Method | Kind::Test) | None
            ),
            Head::Nominal(d) => !self.rigid.contains(&d),
            Head::Stuck(_) | Head::Unknown => true,
            _ => false,
        }
    }

    /// Whether it is an abstract type, `Any` too: a value of it has another
    /// type.
    pub fn is_abstract(&self, h: Head) -> bool {
        matches!(h, Head::Nominal(d) if self.abstracts.contains(&d))
    }

    /// The bound of `Below(P)`, the types within `P`.
    pub fn bound(&self, w: &Whnf) -> Option<Clo> {
        match (w.head, &w.args[..]) {
            (Head::Nominal(d), [bound]) if d == builtin(BELOW) => Some(*bound),
            _ => None,
        }
    }

    /// What a type is known to be within when it is a variable: its bound,
    /// which may be another variable's. `None` for a variable without one.
    fn without_variable(&mut self, mut w: Whnf) -> Option<Whnf> {
        while let Head::Local(l) = w.head {
            let ty = self.locals[l as usize].ty?;
            let ty = self.whnf(ty);
            let bound = self.bound(&ty)?;
            if !self.tick(1) {
                return None;
            }
            w = self.whnf(bound);
        }
        Some(w)
    }

    /// Whether a type is the type `y` or below it. Which types are above
    /// which is the rule that dispatch uses (`methods.rs`); the arguments,
    /// which must be equal, may be more here than a signature can say.
    fn is_below(&mut self, x: &Whnf, y: &Whnf, depth: usize) -> Same {
        let (Head::Nominal(b) | Head::Ref(b)) = y.head else {
            return Same::No;
        };
        let a = match x.head {
            _ if self.is_soft(x.head) => return Same::Unsure,
            Head::Nominal(a) | Head::Ref(a) => a,
            // A function, a universe.
            _ => return Same::No,
        };
        let risen = match a == b {
            true => x.args.clone(),
            false => {
                if self.declared.insert(a) {
                    let read = self.lattice.declare_from(self.defs, &Ty::values_of(&a));
                    self.nominals.extend(read);
                }
                match self.lattice.rise(&a, x.args.len(), &b) {
                    Rise::No => return Same::No,
                    Rise::Unsure => return Same::Unsure,
                    Rise::To(Ty::Applied { args, .. }) => {
                        let env = x.args.iter().rev();
                        let env = env.fold(NIL, |env, a| self.bind(env, Value::Is(*a), None));
                        let terms = args.iter().map(|t| {
                            let node = self.written(t, x.args.len())?;
                            Some(Clo { node, env })
                        });
                        match terms.collect::<Option<Vec<Clo>>>() {
                            Some(args) => args,
                            None => return Same::Unsure,
                        }
                    }
                    Rise::To(_) => Vec::new(),
                }
            }
        };
        if risen.len() != y.args.len() {
            return Same::Unsure;
        }
        let mut out = Same::Yes;
        for (a, b) in risen.into_iter().zip(&y.args) {
            match self.same_at(a, *b, false, depth + 1) {
                Same::Yes => {}
                Same::No => return Same::No,
                Same::Unsure => out = Same::Unsure,
            }
        }
        out
    }

    /// A type of a signature as a node, where `Param(i)` is the variable `i`
    /// of `params`. `None` when it is not a type written with names.
    pub fn written(&mut self, t: &Ty, params: usize) -> Option<NodeId> {
        let name = |m: &mut Self, name: &str| {
            let id: Digest = name.parse().ok()?;
            let nominal = is_builtin_type(&id) || m.defs.declaration(&id).is_some();
            let term = if nominal {
                Term::Nominal(id)
            } else {
                Term::Ref(id)
            };
            m.see_mentioned(&term, &[]);
            Some(m.code.compile(&term, &[]))
        };
        Some(match t {
            Ty::Any => self.code.add(Node::Nominal(builtin("Any"))),
            Ty::Param(i) if (*i as usize) < params => self.code.add(Node::Var(*i)),
            Ty::Named { name: n, .. } => name(self, n)?,
            Ty::Applied { name: n, args } => {
                let head = name(self, n)?;
                let args = args.iter().map(|a| self.written(a, params));
                let args = args.collect::<Option<Vec<NodeId>>>()?;
                self.code.add(Node::App { head, args })
            }
            _ => return None,
        })
    }

    /// Whether parents and bounds say if a value of `x` is one of `y`. Two
    /// variables are two types, whatever their bounds.
    fn goes_by_parents(&mut self, x: &Whnf, y: &Whnf) -> bool {
        let variable = |h: Head| matches!(h, Head::Local(_));
        match (variable(x.head), variable(y.head)) {
            (true, true) => false,
            (true, false) => self.is_abstract(y.head) || self.without_variable(x.clone()).is_some(),
            (false, true) => self.is_abstract(x.head) || self.without_variable(y.clone()).is_some(),
            (false, false) => self.is_abstract(x.head) || self.is_abstract(y.head),
        }
    }

    /// Whether every value of the type `x` is one of `y`, when one of them is
    /// abstract or a variable with a bound: no only when they have none in
    /// common.
    fn takes_values(&mut self, x: &Whnf, y: &Whnf, depth: usize) -> Same {
        let expected_variable = matches!(y.head, Head::Local(_));
        let (Some(x), Some(y)) = (
            self.without_variable(x.clone()),
            self.without_variable(y.clone()),
        ) else {
            return Same::Unsure;
        };
        match self.is_below(&x, &y, depth) {
            Same::No => match self.is_below(&y, &x, depth) {
                Same::No => Same::No,
                // The value may be of the narrower type.
                _ => Same::Unsure,
            },
            Same::Yes if expected_variable => Same::Unsure,
            other => other,
        }
    }

    /// Whether the type `t` itself is within `bound`, as `T<:bound` asks.
    pub fn within(&mut self, t: Clo, bound: Clo) -> Same {
        self.within_at(t, bound, 0)
    }

    fn within_at(&mut self, t: Clo, bound: Clo, depth: usize) -> Same {
        if t == bound || self.same_call(t, bound, depth) {
            return Same::Yes;
        }
        let (x, y) = (self.whnf(t), self.whnf(bound));
        if y.head == Head::Nominal(builtin("Any")) || x.head == Head::Unknown {
            return Same::Yes;
        }
        if x.head == y.head && matches!(x.head, Head::Local(_)) {
            return self.same_at(t, bound, false, depth + 1);
        }
        if self.is_soft(y.head) {
            return Same::Unsure;
        }
        let bound_is_variable = matches!(y.head, Head::Local(_));
        let is_variable = matches!(x.head, Head::Local(_));
        let Some(x) = self.without_variable(x) else {
            return Same::Unsure;
        };
        // `S<:T` with a variable `T`: what is above it says nothing, except
        // that a type outside its bound is outside.
        let mut same = Same::No;
        if !bound_is_variable {
            same = self.is_below(&x, &y, depth);
        }
        if same == Same::No && (is_variable || bound_is_variable) {
            let Some(y) = self.without_variable(y) else {
                return Same::Unsure;
            };
            let below = self.is_below(&x, &y, depth) == Same::No;
            let above = !is_variable || self.is_below(&y, &x, depth) == Same::No;
            if !below || !above {
                same = Same::Unsure;
            }
        }
        same
    }

    /// Whether two terms are the same call, without computing it. The bound
    /// on the depth only means that they are computed then.
    fn same_call(&mut self, a: Clo, b: Clo, depth: usize) -> bool {
        let (x, y) = (self.compute(a, false), self.compute(b, false));
        depth < 16
            && matches!(x.head, Head::Ref(_))
            && x.head == y.head
            && x.args.len() == y.args.len()
            && x.args
                .into_iter()
                .zip(y.args)
                .all(|(a, b)| self.same_at(a, b, false, depth + 1) == Same::Yes)
    }

    /// Whether two types, or terms in them, are the same. With `fits`,
    /// whether a value of the type `a` is one of `b`: a smaller universe is
    /// good for a larger one, and a type for one that is above it.
    pub fn same(&mut self, a: Clo, b: Clo, fits: bool) -> Same {
        self.same_at(a, b, fits, 0)
    }

    fn same_at(&mut self, a: Clo, b: Clo, fits: bool, depth: usize) -> Same {
        let any = Head::Nominal(builtin("Any"));
        let mut unsure = false;
        // Whether a difference counts: under a head that may compute, not.
        let mut work = vec![(a, b, fits, true)];
        while let Some((a, b, fits, counts)) = work.pop() {
            if a == b {
                continue;
            }
            if self.same_call(a, b, depth) {
                continue;
            }
            let (x, y) = (self.whnf(a), self.whnf(b));
            if !self.tick(1) {
                return Same::Unsure;
            }
            let soft = self.is_soft(x.head) || self.is_soft(y.head);
            let one = match (x.head, y.head) {
                (Head::Unknown, _) | (_, Head::Unknown) => continue,
                // Everything fits `Any`; what comes out of it may be anything.
                (_, y) if y == any && fits => continue,
                (x, y) if (x == any) != (y == any) => {
                    unsure = true;
                    continue;
                }
                // The types within a bound are types, and within a wider one.
                (_, Head::Type(_)) if fits && self.bound(&x).is_some() => continue,
                (Head::Type(_), _) if fits && self.bound(&y).is_some() => {
                    unsure = true;
                    continue;
                }
                _ if fits && let (Some(p), Some(q)) = (self.bound(&x), self.bound(&y)) => {
                    match self.within_at(p, q, depth) {
                        Same::Yes => {}
                        Same::No if counts && self.within_at(q, p, depth) == Same::No => {
                            return Same::No;
                        }
                        _ => unsure = true,
                    }
                    continue;
                }
                _ if fits && !soft && self.goes_by_parents(&x, &y) => {
                    match self.takes_values(&x, &y, depth) {
                        Same::Yes => {}
                        Same::No if counts => return Same::No,
                        _ => unsure = true,
                    }
                    continue;
                }
                (Head::Type(m), Head::Type(n)) => m == n || fits && m < n,
                (Head::Prop, Head::Type(_)) => fits,
                (Head::Pi(p), Head::Pi(q)) => {
                    let (
                        Node::Pi {
                            name,
                            usage: u,
                            domain: d,
                            codomain: c,
                        },
                        Node::Pi {
                            usage: v,
                            domain: e,
                            codomain: f,
                            ..
                        },
                    ) = (self.node(p.node), self.node(q.node))
                    else {
                        return Same::Unsure;
                    };
                    let (d, c, e, f) = (*d, *c, *e, *f);
                    // Erased or not is another calling convention.
                    let same = (*u == Usage::Zero) == (*v == Usage::Zero);
                    let name = name.clone();
                    let clo = |node, env| Clo { node, env };
                    // The argument has the type that the user of the
                    // function gives it, which the function must take.
                    let l = self.local(&name, Some(clo(e, q.env)));
                    let (g, h) = (self.bind(p.env, l, None), self.bind(q.env, l, None));
                    work.push((clo(c, g), clo(f, h), fits, counts));
                    work.push((clo(e, q.env), clo(d, p.env), fits, counts));
                    same
                }
                (Head::Lam(p), Head::Lam(q)) => {
                    let (Node::Lam { name, body: c, .. }, Node::Lam { body: f, .. }) =
                        (self.node(p.node), self.node(q.node))
                    else {
                        return Same::Unsure;
                    };
                    let (name, c, f) = (name.clone(), *c, *f);
                    let l = self.local(&name, None);
                    let (g, h) = (self.bind(p.env, l, None), self.bind(q.env, l, None));
                    let clo = |node, env| Clo { node, env };
                    work.push((clo(c, g), clo(f, h), false, counts));
                    true
                }
                // `f` and `x -> f(x)` are the same function: not looked at.
                (Head::Lam(_), _) | (_, Head::Lam(_)) => {
                    unsure = true;
                    continue;
                }
                (Head::Lit(m), Head::Lit(n)) => match (self.node(m), self.node(n)) {
                    (Node::Lit(m), Node::Lit(n)) => m == n,
                    _ => false,
                },
                (m, n) => m == n,
            };
            let counts = counts && !soft;
            if !one || x.args.len() != y.args.len() {
                if counts {
                    return Same::No;
                }
                unsure = true;
                continue;
            }
            for (a, b) in x.args.into_iter().zip(y.args) {
                work.push((a, b, false, counts));
            }
        }
        if unsure { Same::Unsure } else { Same::Yes }
    }

    /// Whether a type mentions a variable numbered `from` or higher. True
    /// also when that takes too long to find out.
    pub fn mentions(&mut self, t: Clo, from: u32) -> bool {
        // The number of binders inside `t` around a subterm.
        let mut work = vec![(t, 0u32)];
        while let Some((t, inside)) = work.pop() {
            if !self.tick(1) {
                return true;
            }
            let mut push = |node: NodeId, more: u32| {
                work.push((Clo { node, env: t.env }, inside + more));
            };
            match &self.code.nodes[t.node as usize] {
                Node::Var(i) if *i < inside => {}
                Node::Var(i) => match self.var(t.env, *i - inside) {
                    Some((Value::Local(l), _)) if l >= from => return true,
                    Some((Value::Is(c), _)) => work.push((c, 0)),
                    _ => {}
                },
                Node::Con { ty, .. } => push(*ty, 0),
                Node::Lam { domain, body, .. } => {
                    domain.iter().for_each(|d| push(*d, 0));
                    push(*body, 1);
                }
                Node::App { head, args } => {
                    push(*head, 0);
                    args.iter().for_each(|a| push(*a, 0));
                }
                Node::Pi {
                    domain, codomain, ..
                } => {
                    push(*domain, 0);
                    push(*codomain, 1);
                }
                Node::Let {
                    ty, value, body, ..
                } => {
                    ty.iter().for_each(|t| push(*t, 0));
                    push(*value, 0);
                    push(*body, 1);
                }
                Node::Match {
                    scrutinee, cases, ..
                } => {
                    push(*scrutinee, 0);
                    cases
                        .iter()
                        .for_each(|c| push(c.body, c.names.len() as u32));
                }
                Node::Hole(t) | Node::Unsafe(t) => push(*t, 0),
                Node::Ref(_)
                | Node::Nominal(_)
                | Node::Type(_)
                | Node::Prop
                | Node::Lit(_)
                | Node::Prim(_)
                | Node::Unresolved(_)
                | Node::Unknown => {}
            }
        }
        false
    }

    /// A type or term as text, cut after about [`SHOWN`] characters.
    pub fn show(&self, t: Clo) -> String {
        let mut out = String::new();
        self.show_in(t, &mut Vec::new(), 0, &mut out);
        if out.chars().count() > SHOWN {
            out = out.chars().take(SHOWN).collect();
            out.push('…');
        }
        out
    }

    /// `names` are the binders inside the shown term. `depth` bounds the
    /// recursion.
    fn show_in(&self, t: Clo, names: &mut Vec<String>, depth: usize, out: &mut String) {
        if depth > 24 || out.len() > 4 * SHOWN {
            out.push('…');
            return;
        }
        let depth = depth + 1;
        let at = |node| Clo { node, env: t.env };
        match self.node(t.node) {
            Node::Var(i) => {
                let i = *i as usize;
                if let Some(n) = names.len().checked_sub(i + 1) {
                    out.push_str(&names[n]);
                    return;
                }
                let mut env = t.env;
                for _ in 0..i - names.len() {
                    env = self.envs.get(env as usize).map_or(NIL, |b| b.next);
                }
                match self.envs.get(env as usize).map(|b| b.value) {
                    Some(Value::Local(l)) => out.push_str(&self.locals[l as usize].name),
                    Some(Value::Is(c)) => self.show_in(c, &mut Vec::new(), depth, out),
                    None => out.push('?'),
                }
            }
            Node::Nominal(d) if *d == builtin(BELOW) => out.push_str(BELOW),
            Node::Ref(d) | Node::Nominal(d) => out.push_str(&(self.names)(d)),
            Node::Con { ty, index } => {
                let d = self.head(*ty);
                self.show_in(at(*ty), names, depth, out);
                let name = d.and_then(|d| self.constructors.get(&d)?.get(*index as usize));
                match name {
                    Some(n) => out.push_str(&format!(".{n}")),
                    None => out.push_str(&format!(".{index}")),
                }
            }
            Node::Lam { name, body, .. } => {
                out.push_str(&format!("({name} -> "));
                names.push(name.clone());
                self.show_in(at(*body), names, depth, out);
                names.pop();
                out.push(')');
            }
            Node::App { head, args } => {
                self.show_in(at(*head), names, depth, out);
                out.push('(');
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    if out.len() > 4 * SHOWN {
                        break;
                    }
                    self.show_in(at(*a), names, depth, out);
                }
                out.push(')');
            }
            Node::Pi {
                name,
                usage,
                domain,
                codomain,
            } => {
                let arrow = matches!(self.node(*domain), Node::Pi { .. });
                // `T<:Real`, as it is written.
                let bound = match self.node(*domain) {
                    Node::App { head, args } => match (self.node(*head), &args[..]) {
                        (Node::Nominal(d), [bound]) if *d == builtin(BELOW) => Some(*bound),
                        _ => None,
                    },
                    _ => None,
                };
                let (domain, sign) = match bound {
                    Some(bound) => (&{ bound }, "<:"),
                    None => (domain, "::"),
                };
                let (open, close) = match (usage, name.as_str()) {
                    (Usage::Zero, _) => (format!("{{{name}{sign}"), "}"),
                    _ if bound.is_some() => (format!("({name}<:"), ")"),
                    (_, "_" | "") if arrow => ("(".into(), ")"),
                    (_, "_" | "") => (String::new(), ""),
                    _ => (format!("({name}::"), ")"),
                };
                out.push_str(&open);
                self.show_in(at(*domain), names, depth, out);
                out.push_str(close);
                out.push_str(" --> ");
                names.push(name.clone());
                self.show_in(at(*codomain), names, depth, out);
                names.pop();
            }
            Node::Let {
                name, value, body, ..
            } => {
                out.push_str(&format!("let {name} = "));
                self.show_in(at(*value), names, depth, out);
                out.push_str("; ");
                names.push(name.clone());
                self.show_in(at(*body), names, depth, out);
                names.pop();
            }
            Node::Match { scrutinee, .. } => {
                out.push_str("match ");
                self.show_in(at(*scrutinee), names, depth, out);
                out.push_str(" …");
            }
            Node::Type(0) => out.push_str("Type"),
            Node::Type(n) => out.push_str(&format!("Type{{{n}}}")),
            Node::Prop => out.push_str("Prop"),
            Node::Lit(l) => out.push_str(&show_lit(l)),
            Node::Prim(p) => out.push_str(&format!("@prim({p})")),
            Node::Hole(_) | Node::Unknown => out.push('?'),
            Node::Unresolved(p) => out.push_str(p),
            Node::Unsafe(t) => self.show_in(at(*t), names, depth, out),
        }
    }
}

fn show_lit(l: &Lit) -> String {
    match l {
        Lit::Int64(x) => x.to_string(),
        Lit::UInt64(x) => format!("{x:#x}"),
        Lit::Float64(x) => format!("{:?}", f64::from_bits(*x)),
        Lit::String(s) => {
            let start: String = s.chars().take(SHOWN).collect();
            format!("{start:?}")
        }
        Lit::Bool(x) => x.to_string(),
        Lit::Char(x) => format!("{x:?}"),
    }
}
