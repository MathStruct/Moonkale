//! Types as values: a term with an environment, looked at only as far as
//! needed. Comparing and showing them. See `sophialang_check.md`.

use std::collections::{HashMap, HashSet};

use sophia_hash::Digest;
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::TYPES;
use sophialang_core::{Kind, Lit, Usage};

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
    pub names: &'n dyn Fn(&Digest) -> String,
    /// Constructor names of a `data`.
    pub constructors: HashMap<Digest, Vec<String>>,
    pub steps: u64,
    pub limit: u64,
}

impl<'n> Types<'n> {
    pub fn new(names: &'n dyn Fn(&Digest) -> String, limit: u64) -> Self {
        Types {
            code: Code::default(),
            envs: Vec::new(),
            locals: Vec::new(),
            kinds: HashMap::new(),
            rigid: TYPES.iter().map(|n| builtin(n)).collect(),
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

    pub fn whnf(&mut self, t: Clo) -> Whnf {
        let Clo { mut node, mut env } = t;
        // Arguments still to come, last first.
        let mut args: Vec<Clo> = Vec::new();
        let head = loop {
            if !self.tick(1) {
                break Head::Unknown;
            }
            let at = Clo { node, env };
            match &self.code.nodes[node as usize] {
                Node::Var(i) => match self.var(env, *i) {
                    Some((Value::Is(c), _)) => Clo { node, env } = c,
                    Some((Value::Local(l), _)) => break Head::Local(l),
                    None => break Head::Unknown,
                },
                Node::App { head, args: more } => {
                    self.steps += more.len() as u64;
                    args.extend(more.iter().rev().map(|a| Clo { node: *a, env }));
                    node = *head;
                }
                Node::Let { value, body, .. } => {
                    let (value, body) = (*value, *body);
                    env = self.bind(env, Value::Is(Clo { node: value, env }), None);
                    node = body;
                }
                Node::Lam { body, .. } => {
                    let body = *body;
                    let Some(arg) = args.pop() else {
                        break Head::Lam(at);
                    };
                    env = self.bind(env, Value::Is(arg), None);
                    node = body;
                }
                Node::Unsafe(t) => node = *t,
                Node::Ref(d) => break Head::Ref(*d),
                Node::Nominal(d) => break Head::Nominal(*d),
                Node::Con { ty, index } => match self.head(*ty) {
                    Some(d) => break Head::Con(d, *index),
                    None => break Head::Stuck(at),
                },
                Node::Pi { .. } => break Head::Pi(at),
                Node::Type(n) => break Head::Type(*n),
                Node::Prop => break Head::Prop,
                Node::Lit(_) => break Head::Lit(node),
                Node::Unknown => break Head::Unknown,
                Node::Match { .. } | Node::Prim(_) | Node::Hole(_) | Node::Unresolved(_) => {
                    break Head::Stuck(at);
                }
            }
        };
        args.reverse();
        Whnf { head, args }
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

    /// Whether two types, or terms in them, are the same. With `fits`, a
    /// smaller universe is good for a larger one.
    pub fn same(&mut self, a: Clo, b: Clo, fits: bool) -> Same {
        let any = Head::Nominal(builtin("Any"));
        let mut unsure = false;
        // Whether a difference counts: under a head that may compute, not.
        let mut work = vec![(a, b, fits, true)];
        while let Some((a, b, fits, counts)) = work.pop() {
            if a == b {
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
                    let l = self.local(&name, Some(clo(d, p.env)));
                    let (g, h) = (self.bind(p.env, l, None), self.bind(q.env, l, None));
                    work.push((clo(c, g), clo(f, h), fits, counts));
                    work.push((clo(d, p.env), clo(e, q.env), false, counts));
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
                let (open, close) = match (usage, name.as_str()) {
                    (Usage::Zero, _) => (format!("{{{name}::"), "}"),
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
