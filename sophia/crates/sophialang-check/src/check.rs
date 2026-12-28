//! The rules, as a machine with its own stack. A term is either inferred (its
//! type is the result) or checked against an expected type. See
//! `sophialang_check.md`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use sophia_hash::Digest;
use sophialang_core::methods::keeps;
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::{BELOW, is_builtin_type};
use sophialang_core::{Body, INDEX_ID, Kind, Lit, Place, Term, Usage};

use crate::code::{Node, NodeId};
use crate::types::{Clo, Env, Head, NIL, Same, Types, Value, Whnf};
use crate::{Checker, MAX_PROBLEMS, Problem, Verdict};

/// What is known of a definition from outside.
struct Global {
    kind: Kind,
    ty: Option<Clo>,
    constructors: Rc<Vec<(String, Clo)>>,
}

#[derive(Clone)]
enum Nominal {
    Type,
    Struct(Struct),
    /// A relation or an abstract type, with its declared type.
    Declared(Clo),
    Other,
}

#[derive(Clone)]
struct Struct {
    /// The type of its constructor, as a function of its type parameters and
    /// the fields.
    makes: Clo,
    /// Its own type: `(T::Type) --> Type`, `None` without parameters.
    ty: Option<Clo>,
    params: usize,
}

/// An application in progress.
#[derive(Clone)]
struct Call {
    /// The application itself, for messages.
    node: NodeId,
    args: Rc<Vec<NodeId>>,
    /// Whether there is an empty group of arguments, `Unit()`.
    made: bool,
    next: usize,
    env: Env,
    /// How many of `args` the innermost application has: `[a, b]`, `v[i]`.
    group: usize,
}

/// The built-in functions of vectors and matrices whose arguments are all
/// looked at before the result is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArrayFunction {
    /// `v[i]` and `m[i, j]`.
    Index,
    Length,
    Size,
    Reshape,
}

impl ArrayFunction {
    fn name(self) -> &'static str {
        match self {
            ArrayFunction::Index => "getindex",
            ArrayFunction::Length => "length",
            ArrayFunction::Size => "size",
            ArrayFunction::Reshape => "reshape",
        }
    }
}

/// What waits for a type. `goal` is the expected type of a whole term.
enum Frame {
    /// An element of `[a, b]`; `first` is the type of the first.
    Literal {
        call: Call,
        first: Option<Clo>,
    },
    /// The first argument of `getindex`: a vector, or a type.
    Indexed {
        call: Call,
    },
    /// An element of `T[a, b]`.
    Elements {
        call: Call,
        element: Clo,
    },
    /// An argument of a built-in function of arrays; `types` are those before.
    ArrayCall {
        call: Call,
        function: ArrayFunction,
        types: Vec<Clo>,
    },
    /// The type must fit the goal.
    Fits {
        at: Clo,
        goal: Clo,
    },
    /// The type must be a universe, and is then handed on.
    Sort {
        at: Clo,
    },
    PiDomain {
        at: Clo,
    },
    PiCodomain {
        at: Clo,
        domain: u32,
    },
    /// A hole's written type was checked; it is the hole's type.
    HoleType {
        ty: Clo,
    },
    LetType {
        at: Clo,
        goal: Option<Clo>,
    },
    LetValue {
        at: Clo,
        ty: Option<Clo>,
        goal: Option<Clo>,
    },
    /// A function without an expected type: its domain, then its body.
    LamDomain {
        at: Clo,
    },
    LamBody {
        at: Clo,
        domain: Clo,
        from: u32,
    },
    /// A function's written domain was checked; the expected one follows.
    Domain {
        at: Clo,
        goal: Clo,
    },
    /// A function applied where it is written: its domain, its argument.
    BetaDomain {
        lam: Clo,
        call: Call,
    },
    BetaArgument {
        lam: Clo,
        call: Call,
        ty: Option<Clo>,
    },
    /// The type of the function called, up to argument `call.next`.
    Function {
        call: Call,
    },
    Argument {
        call: Call,
        codomain: Clo,
    },
    FirstOperand {
        op: &'static str,
        call: Call,
    },
    SecondOperand {
        op: &'static str,
        call: Call,
        first: Clo,
    },
    Scrutinee {
        at: Clo,
        goal: Option<Clo>,
    },
    Case(CaseFrame),
}

/// A `match` whose case `next - 1` has just been checked.
struct CaseFrame {
    at: Clo,
    goal: Option<Clo>,
    next: usize,
    family: Rc<Vec<(String, Clo)>>,
    /// What the matched type is applied to.
    args: Vec<Clo>,
    /// The first variable of the case checked last.
    from: u32,
}

enum State {
    Infer(Clo),
    Check(Clo, Clo),
    Return(Clo),
}

struct Machine<'c, 'd> {
    c: &'c Checker<'d>,
    t: Types<'c>,
    globals: HashMap<Digest, Rc<Global>>,
    nominals: HashMap<Digest, Nominal>,
    prims: HashMap<String, Clo>,
    frames: Vec<Frame>,
    verdict: Verdict,
    part: usize,
    unknown: Clo,
}

pub(crate) fn check(c: &Checker<'_>, id: &Digest) -> Verdict {
    let mut t = Types::new(c.defs, c.names, c.steps);
    let unknown = t.closed(Node::Unknown);
    let mut m = Machine {
        c,
        t,
        globals: HashMap::new(),
        nominals: HashMap::new(),
        prims: HashMap::new(),
        frames: Vec::new(),
        verdict: Verdict::default(),
        part: 0,
        unknown,
    };
    m.definition(id);
    if m.t.steps > m.t.limit {
        let message = format!("it took more than {} steps", m.t.limit);
        // What was found before is still true.
        m.verdict.undecided.push(Problem {
            message,
            place: Place::default(),
        });
    }
    m.verdict.nominals = std::mem::take(&mut m.t.nominals).into_iter().collect();
    m.verdict.unfolded = std::mem::take(&mut m.t.unfolded).into_iter().collect();
    m.verdict
}

const COMPARISONS: [&str; 6] = ["==", "!=", "<", "<=", ">", ">="];
const COMPARED: [&str; 6] = ["Int64", "UInt64", "Float64", "Char", "String", "Bool"];
/// The built-in types of arrays, each of its elements' type.
const ARRAYS: [&str; 2] = ["Vector", "Matrix"];
const OPERATORS: [&str; 10] = ["+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">="];

impl Machine<'_, '_> {
    fn problem(&self, message: String, node: NodeId) -> Problem {
        Problem {
            message,
            place: Place {
                part: self.part,
                path: self.t.code.path(node),
            },
        }
    }

    /// Reports what does not fit. The type of the place is unknown then, so
    /// that one mistake gives one message.
    fn wrong(&mut self, message: String, node: NodeId) -> Clo {
        let p = self.problem(message, node);
        // A comparison cut short by the bound proves nothing.
        let list = match self.t.steps > self.t.limit {
            true => return self.unknown,
            false => &mut self.verdict.wrong,
        };
        if list.len() < MAX_PROBLEMS && !list.contains(&p) {
            list.push(p);
        }
        self.unknown
    }

    fn undecided(&mut self, message: impl Into<String>, node: NodeId) -> Clo {
        let p = self.problem(message.into(), node);
        let list = &mut self.verdict.undecided;
        if list.len() < MAX_PROBLEMS && !list.contains(&p) {
            list.push(p);
        }
        self.unknown
    }

    fn definition(&mut self, id: &Digest) {
        let Some((def, group)) = self.c.defs.load(id) else {
            self.undecided("it cannot be read", self.unknown.node);
            return;
        };
        let terms = def.terms();
        let roots: Vec<Clo> = terms
            .iter()
            .map(|t| Clo {
                node: self.t.code.compile(t, &group),
                env: NIL,
            })
            .collect();
        for t in &terms {
            self.t.see_mentioned(t, &group);
        }
        if let Some(ty) = def.ty.as_ref().map(|_| roots[0]) {
            self.is_type(ty, 0);
            if matches!(def.kind, Kind::Data | Kind::Relation) {
                self.gives_universe(ty, def.kind);
            }
        }
        match &def.body {
            Body::Term(_) => {
                let last = roots.len() - 1;
                let ty = match def.kind {
                    Kind::Test => self.t.builtin("Bool"),
                    _ => match def.ty {
                        Some(_) => roots[0],
                        None => self.undecided("it has no declared type", roots[0].node),
                    },
                };
                self.part = last;
                self.run(State::Check(roots[last], ty));
            }
            Body::None => {}
            Body::Constructors(cs) => {
                for (i, c) in cs.iter().enumerate() {
                    let at = roots[roots.len() - cs.len() + i];
                    self.is_type(at, roots.len() - cs.len() + i);
                    if self.result(at).0 != Some(*id) {
                        // A shorthand for the type is not followed here: a
                        // case reads its fields' types off this result.
                        let message = format!("the constructor `{}` gives another type", c.name);
                        let found = self.result(at).0;
                        match found {
                            Some(d)
                                if !self.t.rigid.contains(&d) && self.t.is_soft(Head::Ref(d)) =>
                            {
                                self.undecided(message, at.node)
                            }
                            _ => self.wrong(message, at.node),
                        };
                    }
                }
            }
            Body::Fields(fs) => {
                let first = roots.len() - fs.len();
                let env = match first {
                    0 => NIL,
                    _ => self.parameters(roots[0]).1,
                };
                for (i, r) in roots.iter().enumerate().skip(first) {
                    self.is_type(Clo { env, ..*r }, i);
                }
            }
            Body::Rule { vars, .. } => {
                // The variables have no written types: their first use gives
                // them one.
                let env = vars.iter().fold(NIL, |env, b| {
                    let v = self.t.local(&b.name, None);
                    self.t.bind(env, v, None)
                });
                for (i, r) in roots.iter().enumerate() {
                    self.part = i;
                    let prop = self.t.closed(Node::Prop);
                    self.run(State::Check(Clo { env, ..*r }, prop));
                }
            }
        }
    }

    /// Goes below the parameters of a declared type: what it gives, and the
    /// environment there.
    fn parameters(&mut self, ty: Clo) -> (Whnf, Env) {
        let mut end = ty;
        loop {
            let w = self.t.whnf(end);
            let Head::Pi(pi) = w.head else {
                return (w, end.env);
            };
            let Node::Pi {
                name,
                domain,
                codomain,
                ..
            } = self.t.node(pi.node).clone()
            else {
                return (w, end.env);
            };
            let domain = Clo {
                node: domain,
                env: pi.env,
            };
            let v = self.t.local(&name, Some(domain));
            end = Clo {
                node: codomain,
                env: self.t.bind(pi.env, v, None),
            };
        }
    }

    /// The declared type of a `data` ends in a universe, a relation's in `Prop`.
    fn gives_universe(&mut self, ty: Clo, kind: Kind) {
        let w = self.parameters(ty).0;
        let fits = match w.head {
            Head::Prop | Head::Unknown => true,
            Head::Type(_) => kind == Kind::Data,
            // `Below(Shape)`, a parent.
            _ => kind == Kind::Data && self.t.bound(&w).is_some(),
        };
        if !fits {
            let message = format!("the result of a `{}` is no universe", kind.as_str());
            match self.is_open(&w) {
                true => self.undecided(message, ty.node),
                false => self.wrong(message, ty.node),
            };
        }
    }

    fn is_type(&mut self, at: Clo, part: usize) {
        self.part = part;
        self.frames.push(Frame::Sort { at });
        self.run(State::Infer(at));
    }

    fn run(&mut self, mut state: State) {
        loop {
            if !self.t.tick(1) {
                self.frames.clear();
                return;
            }
            state = match state {
                State::Infer(at) => self.infer(at),
                State::Check(at, goal) => self.check(at, goal),
                State::Return(ty) => match self.frames.pop() {
                    Some(f) => self.resume(f, ty),
                    None => return,
                },
            };
        }
    }

    // What is known from outside.

    fn global(&mut self, d: Digest) -> Option<Rc<Global>> {
        if let Some(g) = self.globals.get(&d) {
            return Some(g.clone());
        }
        let (def, group) = self.c.defs.load(&d)?;
        self.t.see(d, &def);
        let mut types: Vec<&Term> = def.ty.iter().collect();
        if let Body::Constructors(cs) = &def.body {
            types.extend(cs.iter().map(|c| &c.ty));
        }
        for t in &types {
            self.t.see_mentioned(t, &group);
        }
        let mut clos = types.into_iter().map(|t| Clo {
            node: self.t.code.compile(t, &group),
            env: NIL,
        });
        let ty = def.ty.as_ref().and_then(|_| clos.next());
        let constructors = match &def.body {
            Body::Constructors(cs) => cs.iter().map(|c| c.name.clone()).zip(clos).collect(),
            _ => Vec::new(),
        };
        let g = Rc::new(Global {
            kind: def.kind,
            ty,
            constructors: Rc::new(constructors),
        });
        self.globals.insert(d, g.clone());
        Some(g)
    }

    fn nominal(&mut self, id: Digest) -> Nominal {
        if let Some(n) = self.nominals.get(&id) {
            return n.clone();
        }
        let declared = self.c.defs.declaration(&id);
        let n = match declared.and_then(|d| self.c.defs.load(&d)) {
            _ if is_builtin_type(&id) => Nominal::Type,
            Some((def, _)) if def.kind == Kind::Abstract && def.ty.is_none() => Nominal::Type,
            Some((def, group)) => match (&def.body, &def.ty) {
                (Body::Fields(_), ty) => {
                    let makes = def.struct_constructor(id).unwrap_or_default();
                    let params = def.type_parameters().len();
                    let ty = ty.as_ref().filter(|_| params > 0);
                    let mut read = |t: &Term| {
                        self.t.see_mentioned(t, &group);
                        Clo {
                            node: self.t.code.compile(t, &group),
                            env: NIL,
                        }
                    };
                    Nominal::Struct(Struct {
                        makes: read(&makes),
                        ty: ty.map(read),
                        params,
                    })
                }
                (_, Some(ty)) if matches!(def.kind, Kind::Relation | Kind::Abstract) => {
                    self.t.see_mentioned(ty, &group);
                    Nominal::Declared(Clo {
                        node: self.t.code.compile(ty, &group),
                        env: NIL,
                    })
                }
                _ => Nominal::Other,
            },
            None => Nominal::Other,
        };
        self.nominals.insert(id, n.clone());
        n
    }

    /// The constructors of a type that a `match` can be on.
    fn family(&mut self, ty: Digest) -> Option<Rc<Vec<(String, Clo)>>> {
        if ty == builtin("Bool") {
            let b = self.t.builtin("Bool");
            return Some(Rc::new(vec![("false".into(), b), ("true".into(), b)]));
        }
        if self.global(ty).is_some_and(|g| g.kind == Kind::Data) {
            return self.global(ty).map(|g| g.constructors.clone());
        }
        match self.nominal(ty) {
            Nominal::Struct(s) => Some(Rc::new(vec![((self.c.names)(&ty), s.makes)])),
            _ => None,
        }
    }

    /// What a constructor's type gives: the type's name and arguments.
    fn result(&self, at: Clo) -> (Option<Digest>, Vec<NodeId>) {
        let mut node = at.node;
        while let Node::Pi { codomain, .. } = self.t.node(node) {
            node = *codomain;
        }
        let head = self.t.head(node);
        let mut groups = Vec::new();
        while let Node::App { head, args } = self.t.node(node) {
            groups.push(args.clone());
            node = *head;
        }
        (head, groups.into_iter().rev().flatten().collect())
    }

    // The rules.

    fn infer(&mut self, at: Clo) -> State {
        State::Return(match self.t.node(at.node).clone() {
            Node::Var(i) => match self.t.var(at.env, i) {
                Some((_, Some(ty))) => ty,
                Some((_, None)) => {
                    let name = self.t.show(at);
                    self.undecided(format!("the type of `{name}` is not known here"), at.node)
                }
                None => self.undecided("a variable that nothing binds", at.node),
            },
            Node::Ref(d) => {
                let g = self.global(d);
                match g.and_then(|g| g.ty) {
                    Some(ty) => ty,
                    None => self.undecided("a definition without a type", at.node),
                }
            }
            // Built in, so there is no declaration to read it from.
            Node::Nominal(id) if ARRAYS.map(builtin).contains(&id) => self.of_a_type(0),
            Node::Nominal(id) if id == builtin(BELOW) => self.of_a_type(1),
            Node::Nominal(id) => match self.nominal(id) {
                Nominal::Struct(Struct { ty: Some(ty), .. }) => ty,
                Nominal::Type | Nominal::Struct(_) => self.t.closed(Node::Type(0)),
                Nominal::Declared(ty) => ty,
                Nominal::Other => self.generic(at),
            },
            Node::Con { ty, index } => {
                let written = matches!(self.t.node(ty), Node::Ref(_) | Node::Nominal(_));
                let family = self.t.head(ty).and_then(|d| self.family(d));
                match family.as_ref().and_then(|f| f.get(index as usize)) {
                    Some((_, ty)) if written => *ty,
                    _ => self.undecided("a constructor of a type like this", at.node),
                }
            }
            Node::Lam {
                domain: Some(d), ..
            } => {
                let d = Clo { node: d, ..at };
                self.frames.push(Frame::LamDomain { at });
                self.frames.push(Frame::Sort { at: d });
                return State::Infer(d);
            }
            Node::Lam { .. } => self.undecided(
                "the type of a function that is written without one",
                at.node,
            ),
            Node::App { .. } => return self.application(at),
            Node::Pi { domain, .. } => {
                self.frames.push(Frame::PiDomain { at });
                return State::Infer(Clo { node: domain, ..at });
            }
            Node::Let { .. } => return self.binding(at, None),
            Node::Match { scrutinee, .. } => {
                self.frames.push(Frame::Scrutinee { at, goal: None });
                return State::Infer(Clo {
                    node: scrutinee,
                    ..at
                });
            }
            Node::Type(n) => match n.checked_add(1) {
                Some(n) => self.t.closed(Node::Type(n)),
                None => self.undecided("a universe above the largest one", at.node),
            },
            Node::Prop => self.t.closed(Node::Type(0)),
            Node::Lit(l) => self.t.builtin(match l {
                Lit::Int64(_) => "Int64",
                Lit::UInt64(_) => "UInt64",
                Lit::Float64(_) => "Float64",
                Lit::String(_) => "String",
                Lit::Bool(_) => "Bool",
                Lit::Char(_) => "Char",
            }),
            Node::Prim(p) => match self.prim(&p) {
                Some(ty) => ty,
                None => self.undecided(format!("the primitive `{p}` has no known type"), at.node),
            },
            Node::Hole(ty) => {
                self.undecided("a hole", at.node);
                let ty = Clo { node: ty, ..at };
                self.frames.push(Frame::HoleType { ty });
                self.frames.push(Frame::Sort { at: ty });
                return State::Infer(ty);
            }
            Node::Unresolved(p) => self.undecided(format!("`{p}` is not defined"), at.node),
            Node::Unsafe(t) => return State::Infer(Clo { node: t, ..at }),
            Node::Unknown => self.unknown,
        })
    }

    /// `Vector : Type --> Type`, the same for `Matrix`, and `Below : Type -->
    /// Type{1}`, whose values are types.
    fn of_a_type(&mut self, level: u32) -> Clo {
        let domain = self.t.code.add(Node::Type(0));
        let codomain = self.t.code.add(Node::Type(level));
        let node = self.t.code.add(Node::Pi {
            name: "A".into(),
            usage: Usage::Many,
            domain,
            codomain,
        });
        Clo { node, env: NIL }
    }

    fn generic(&mut self, at: Clo) -> Clo {
        let name = self.t.show(at);
        self.undecided(format!("`{name}` needs dispatch (B-131)"), at.node)
    }

    fn prim(&mut self, name: &str) -> Option<Clo> {
        if let Some(ty) = self.prims.get(name) {
            return Some(*ty);
        }
        let ty = Clo {
            node: self.t.code.compile(self.c.prims.get(name)?, &[]),
            env: NIL,
        };
        self.prims.insert(name.into(), ty);
        Some(ty)
    }

    fn check(&mut self, at: Clo, goal: Clo) -> State {
        match self.t.node(at.node).clone() {
            Node::Lam { domain, .. } => {
                if let Some(d) = domain {
                    let d = Clo { node: d, ..at };
                    self.frames.push(Frame::Domain { at, goal });
                    self.frames.push(Frame::Sort { at: d });
                    return State::Infer(d);
                }
                self.function(at, goal)
            }
            Node::Let { .. } => self.binding(at, Some(goal)),
            Node::Match { scrutinee, .. } => {
                self.frames.push(Frame::Scrutinee {
                    at,
                    goal: Some(goal),
                });
                State::Infer(Clo {
                    node: scrutinee,
                    ..at
                })
            }
            Node::Unsafe(t) => State::Check(Clo { node: t, ..at }, goal),
            Node::Var(i) => {
                // A rule's variable takes the type of its first use.
                if let Some((Value::Local(l), None)) = self.t.var(at.env, i) {
                    self.t.locals[l as usize].ty = Some(goal);
                    return State::Return(goal);
                }
                self.frames.push(Frame::Fits { at, goal });
                State::Infer(at)
            }
            _ => {
                self.frames.push(Frame::Fits { at, goal });
                State::Infer(at)
            }
        }
    }

    /// A function against its expected type; its own domain is a type.
    fn function(&mut self, at: Clo, goal: Clo) -> State {
        let Node::Lam {
            name, domain, body, ..
        } = self.t.node(at.node).clone()
        else {
            return State::Return(self.unknown);
        };
        let w = self.t.whnf(goal);
        let Head::Pi(pi) = w.head else {
            let ty = self.t.show(goal);
            let message = format!("a function where `{ty}` is expected");
            if w.head != Head::Unknown {
                match self.is_open(&w) {
                    true => self.undecided(message, at.node),
                    false => self.wrong(message, at.node),
                };
            }
            return State::Return(goal);
        };
        let Node::Pi {
            domain: expected,
            codomain,
            ..
        } = self.t.node(pi.node).clone()
        else {
            return State::Return(self.unknown);
        };
        let expected = Clo {
            node: expected,
            env: pi.env,
        };
        if let Some(d) = domain {
            let d = Clo { node: d, ..at };
            // It must take what is given to a function of the expected type.
            self.compare(d, expected, d, |expected, found, _| {
                format!("the parameter `{name}` has type `{found}`, where `{expected}` is expected")
            });
        }
        let v = self.t.local(&name, Some(expected));
        let env = self.t.bind(at.env, v, None);
        let outer = self.t.bind(pi.env, v, None);
        State::Check(
            Clo { node: body, env },
            Clo {
                node: codomain,
                env: outer,
            },
        )
    }

    fn binding(&mut self, at: Clo, goal: Option<Clo>) -> State {
        let Node::Let { ty, value, .. } = *self.t.node(at.node) else {
            return State::Return(self.unknown);
        };
        if let Some(ty) = ty {
            let ty = Clo { node: ty, ..at };
            self.frames.push(Frame::LetType { at, goal });
            self.frames.push(Frame::Sort { at: ty });
            return State::Infer(ty);
        }
        self.frames.push(Frame::LetValue { at, ty: None, goal });
        State::Infer(Clo { node: value, ..at })
    }

    /// A whole chain of calls, `f(a)(b, c)`, at once.
    fn application(&mut self, at: Clo) -> State {
        let mut head = at.node;
        let mut groups = Vec::new();
        let mut made = false;
        loop {
            match self.t.node(head) {
                Node::App { head: h, args } => {
                    made |= args.is_empty();
                    groups.push(args.clone());
                    head = *h;
                }
                Node::Unsafe(t) => head = *t,
                _ => break,
            }
        }
        let group = groups.last().map_or(0, Vec::len);
        let args: Vec<NodeId> = groups.into_iter().rev().flatten().collect();
        let call = Call {
            node: at.node,
            args: Rc::new(args),
            made,
            next: 0,
            env: at.env,
            group,
        };
        self.call(Clo { node: head, ..at }, call)
    }

    /// Calls `f`, which need not be in the arguments' environment.
    fn call(&mut self, f: Clo, call: Call) -> State {
        let arg = call.args.get(call.next).copied();
        match self.t.node(f.node).clone() {
            Node::Lam { domain, .. } if arg.is_some() => {
                let Some(d) = domain else {
                    let arg = Clo {
                        node: arg.unwrap_or(f.node),
                        env: call.env,
                    };
                    self.frames.push(Frame::BetaArgument {
                        lam: f,
                        call,
                        ty: None,
                    });
                    return State::Infer(arg);
                };
                let d = Clo { node: d, ..f };
                self.frames.push(Frame::BetaDomain { lam: f, call });
                self.frames.push(Frame::Sort { at: d });
                State::Infer(d)
            }
            Node::Nominal(id) if id == builtin("vect") => self.literal(call, None),
            Node::Nominal(id) if id == builtin("getindex") && call.group >= 1 => {
                let first = Clo {
                    node: call.args[0],
                    env: call.env,
                };
                self.frames.push(Frame::Indexed { call });
                State::Infer(first)
            }
            Node::Nominal(id) if id == builtin("length") && call.group == 1 => {
                self.array_call(call, ArrayFunction::Length, Vec::new())
            }
            Node::Nominal(id) if id == builtin("size") && call.group == 2 => {
                self.array_call(call, ArrayFunction::Size, Vec::new())
            }
            Node::Nominal(id) if id == builtin("reshape") && call.group == 3 => {
                self.array_call(call, ArrayFunction::Reshape, Vec::new())
            }
            Node::Nominal(id) => {
                let op = OPERATORS.into_iter().find(|n| builtin(n) == id);
                match (op, self.nominal(id)) {
                    (Some(op), _) if call.args.len() == 2 => {
                        let first = Clo {
                            node: call.args[0],
                            env: call.env,
                        };
                        self.frames.push(Frame::FirstOperand { op, call });
                        State::Infer(first)
                    }
                    // `Point(1, 2)`, and `Unit()` without a field.
                    // With its type arguments only, `Dual(Float64)`, it is
                    // the type.
                    (_, Nominal::Struct(s)) => {
                        let is_type = !call.made && call.args.len() - call.next <= s.params;
                        let ty = s.ty.filter(|_| is_type).unwrap_or(s.makes);
                        self.frames.push(Frame::Function { call });
                        State::Return(ty)
                    }
                    _ => {
                        self.frames.push(Frame::Function { call });
                        State::Infer(f)
                    }
                }
            }
            _ => {
                self.frames.push(Frame::Function { call });
                State::Infer(f)
            }
        }
    }

    /// The next element of `[a, b]`, or the vector of them.
    fn literal(&mut self, call: Call, first: Option<Clo>) -> State {
        if call.next < call.group {
            let element = Clo {
                node: call.args[call.next],
                env: call.env,
            };
            self.frames.push(Frame::Literal { call, first });
            return State::Infer(element);
        }
        let element = first.unwrap_or_else(|| self.t.builtin("Any"));
        let result = self.array_of("Vector", element);
        self.built_in_gives(call, result)
    }

    /// Whether the element of type `ty` goes with the `first`, which is what
    /// the run asks: one type, that it sees whole. Otherwise the literal's
    /// type is what this returns.
    fn element(&mut self, call: &Call, first: Clo, ty: Clo) -> Option<State> {
        let w = self.t.whnf(ty);
        if w.head == Head::Unknown {
            return Some(self.built_in_gives(call.clone(), self.unknown));
        }
        // Not the type itself: a value of it says more, or nothing.
        let open =
            self.is_open(&w) || matches!(w.head, Head::Pi(_) | Head::Local(_)) || self.erases(&w);
        let same = match open {
            true => Same::Unsure,
            false => self.t.same(first, ty, false),
        };
        let message = match same {
            Same::Yes => return None,
            _ => format!(
                "a vector of `{}` and `{}`",
                self.t.show(first),
                self.t.show(ty)
            ),
        };
        let node = call.args[call.next];
        let result = match same {
            Same::No => self.wrong(message, node),
            _ => self.undecided(format!("whether it is one type: {message}"), node),
        };
        Some(self.built_in_gives(call.clone(), result))
    }

    /// Whether a value of this type does not say all of it (SP-016).
    fn erases(&mut self, w: &Whnf) -> bool {
        match w.head {
            Head::Ref(d) if !w.args.is_empty() => !keeps(self.c.defs, &d).iter().all(|kept| *kept),
            _ => false,
        }
    }

    /// `getindex` after its first argument, of type `ty`.
    fn indexed(&mut self, call: Call, ty: Clo) -> State {
        let w = self.t.whnf(ty);
        match w.head {
            // `T[a, b]`.
            Head::Type(_) => {
                let element = Clo {
                    node: call.args[0],
                    env: call.env,
                };
                let call = Call { next: 1, ..call };
                self.elements(call, element)
            }
            Head::Nominal(d)
                if d == builtin("Vector") && call.group == 2
                    || d == builtin("Matrix") && call.group == 3 =>
            {
                self.array_call(call, ArrayFunction::Index, vec![ty])
            }
            Head::Unknown => self.built_in_gives(call, self.unknown),
            _ => {
                let result = self.undecided("`getindex` needs dispatch (B-131)", call.node);
                self.built_in_gives(call, result)
            }
        }
    }

    /// The next element of `T[a, b]`, or the vector of them.
    fn elements(&mut self, call: Call, element: Clo) -> State {
        if call.next < call.group {
            let at = Clo {
                node: call.args[call.next],
                env: call.env,
            };
            self.frames.push(Frame::Elements { call, element });
            return State::Check(at, element);
        }
        let result = self.array_of("Vector", element);
        self.built_in_gives(call, result)
    }

    /// The next argument of a built-in function of arrays, or its result, when
    /// the types of all are known.
    fn array_call(&mut self, call: Call, function: ArrayFunction, types: Vec<Clo>) -> State {
        if let Some(&node) = call.args[..call.group].get(types.len()) {
            let arg = Clo {
                node,
                env: call.env,
            };
            self.frames.push(Frame::ArrayCall {
                call,
                function,
                types,
            });
            return State::Infer(arg);
        }
        let result = self.array_result(&call, function, &types);
        self.built_in_gives(call, result)
    }

    fn array_result(&mut self, call: &Call, function: ArrayFunction, types: &[Clo]) -> Clo {
        let seen: Vec<Whnf> = types.iter().map(|t| self.t.whnf(*t)).collect();
        if seen.iter().any(|w| w.head == Head::Unknown) {
            return self.unknown;
        }
        let [vector, matrix, int, uint] = ["Vector", "Matrix", "Int64", "UInt64"].map(builtin);
        let is = |w: &Whnf, id: Digest| w.head == Head::Nominal(id);
        let element = seen[0].args.first().copied().unwrap_or(self.unknown);
        let rest = &seen[1..];
        let known = match function {
            ArrayFunction::Length => is(&seen[0], vector) || is(&seen[0], matrix),
            ArrayFunction::Size => is(&seen[0], matrix) && is(&rest[0], int),
            ArrayFunction::Reshape => is(&seen[0], vector) && rest.iter().all(|w| is(w, int)),
            ArrayFunction::Index => {
                let integer = |w: &Whnf| is(w, int) || is(w, uint);
                let index = |w: &Whnf| matches!(w.head, Head::Ref(d) if d.to_hex() == INDEX_ID);
                if let Some(i) = rest.iter().position(integer)
                    && rest.iter().all(|w| integer(w) || index(w))
                {
                    let ty = self.t.show(types[i + 1]);
                    let message = format!("an array is indexed by an `Index`, not by `{ty}`");
                    return self.wrong(message, call.args[i + 1]);
                }
                rest.iter().all(index)
            }
        };
        match function {
            // A method may take it.
            _ if !known => {
                let name = function.name();
                self.undecided(format!("`{name}` needs dispatch (B-131)"), call.node)
            }
            ArrayFunction::Length | ArrayFunction::Size => self.t.builtin("Int64"),
            ArrayFunction::Reshape => self.array_of("Matrix", element),
            ArrayFunction::Index => element,
        }
    }

    /// `Vector(element)`, or `Matrix(element)`.
    fn array_of(&mut self, name: &str, element: Clo) -> Clo {
        let env = self.t.bind(NIL, Value::Is(element), None);
        let head = self.t.code.add(Node::Nominal(builtin(name)));
        let arg = self.t.code.add(Node::Var(0));
        let node = self.t.code.add(Node::App {
            head,
            args: vec![arg],
        });
        Clo { node, env }
    }

    /// The result of a built-in function, which further arguments may be
    /// given to.
    fn built_in_gives(&mut self, call: Call, result: Clo) -> State {
        let call = Call {
            next: call.group,
            ..call
        };
        self.next_argument(call, result)
    }

    /// Whether more knowledge could make the type another one.
    fn is_open(&self, w: &Whnf) -> bool {
        self.t.is_soft(w.head) || self.t.is_abstract(w.head)
    }

    fn is_any(&self, w: &Whnf) -> bool {
        w.head == Head::Nominal(builtin("Any"))
    }

    /// Whether `found` can be used where `expected` is wanted. Reports if
    /// not, at `at`.
    fn compare(
        &mut self,
        at: Clo,
        found: Clo,
        expected: Clo,
        message: impl Fn(&str, &str, &str) -> String,
    ) {
        let (f, e) = (self.t.whnf(found), self.t.whnf(expected));
        if self.is_any(&e) || f.head == Head::Unknown || e.head == Head::Unknown {
            return;
        }
        let same = match self.is_any(&f) {
            true => Same::Unsure,
            false => self.t.same(found, expected, true),
        };
        if same == Same::Yes {
            return;
        }
        let (f, e, t) = (self.t.show(found), self.t.show(expected), self.t.show(at));
        let text = message(&f, &e, &t);
        match same {
            Same::No => self.wrong(text, at.node),
            _ => self.undecided(format!("whether it fits: {text}"), at.node),
        };
    }

    /// Whether `goal` is `Below(P)` and `at` a type, of the type `ty`: then
    /// the type itself must be within `P`. Reports if not.
    fn in_bound(&mut self, at: Clo, ty: Clo, goal: Clo) -> bool {
        let w = self.t.whnf(goal);
        let Some(bound) = self.t.bound(&w) else {
            return false;
        };
        let w = self.t.whnf(ty);
        if !matches!(w.head, Head::Type(_)) && self.t.bound(&w).is_none() {
            return false;
        }
        let same = self.t.within(at, bound);
        let (t, bound) = (self.t.show(at), self.t.show(bound));
        let message = format!("`{t}` is not within `{bound}`");
        match same {
            Same::Yes => {}
            Same::No => {
                self.wrong(message, at.node);
            }
            Same::Unsure => {
                let message = format!("whether `{t}` is within `{bound}`");
                self.undecided(message, at.node);
            }
        }
        true
    }

    /// The level of a universe, `None` for `Prop`. Reports anything else.
    fn sort(&mut self, at: Clo, ty: Clo) -> Option<u32> {
        let w = self.t.whnf(ty);
        match w.head {
            Head::Type(n) => return Some(n),
            Head::Prop => return None,
            _ => {}
        }
        if w.head == Head::Unknown || self.t.bound(&w).is_some() {
            return Some(0);
        }
        let (t, ty) = (self.t.show(at), self.t.show(ty));
        let message = format!("`{t}` is used as a type, and has type `{ty}`");
        if self.is_open(&w) {
            self.undecided(message, at.node);
        } else {
            self.wrong(message, at.node);
        }
        Some(0)
    }

    fn resume(&mut self, frame: Frame, ty: Clo) -> State {
        match frame {
            Frame::Fits { at, goal } => {
                if self.in_bound(at, ty, goal) {
                    return State::Return(goal);
                }
                self.compare(at, ty, goal, |f, e, t| {
                    format!("`{t}` has type `{f}`, where `{e}` is expected")
                });
                State::Return(goal)
            }
            Frame::Sort { at } => {
                self.sort(at, ty);
                State::Return(ty)
            }
            Frame::HoleType { ty } => State::Return(ty),
            Frame::PiDomain { at } => {
                let Node::Pi {
                    name,
                    domain,
                    codomain,
                    ..
                } = self.t.node(at.node).clone()
                else {
                    return State::Return(self.unknown);
                };
                let d = Clo { node: domain, ..at };
                let level = self.sort(d, ty).unwrap_or(0);
                let v = self.t.local(&name, Some(d));
                let env = self.t.bind(at.env, v, None);
                let at = Clo {
                    node: codomain,
                    env,
                };
                self.frames.push(Frame::PiCodomain { at, domain: level });
                State::Infer(at)
            }
            Frame::PiCodomain { at, domain } => {
                let sort = match self.sort(at, ty) {
                    Some(n) => Node::Type(n.max(domain)),
                    None => Node::Prop,
                };
                State::Return(self.t.closed(sort))
            }
            Frame::LetType { at, goal } => {
                let Node::Let {
                    ty: Some(ty),
                    value,
                    ..
                } = *self.t.node(at.node)
                else {
                    return State::Return(self.unknown);
                };
                let ty = Clo { node: ty, ..at };
                self.frames.push(Frame::LetValue {
                    at,
                    ty: Some(ty),
                    goal,
                });
                State::Check(Clo { node: value, ..at }, ty)
            }
            Frame::LetValue { at, ty: own, goal } => {
                let Node::Let { value, body, .. } = *self.t.node(at.node) else {
                    return State::Return(self.unknown);
                };
                let value = Value::Is(Clo { node: value, ..at });
                let env = self.t.bind(at.env, value, own.or(Some(ty)));
                let body = Clo { node: body, env };
                match goal {
                    Some(goal) => State::Check(body, goal),
                    None => State::Infer(body),
                }
            }
            Frame::LamDomain { at } => {
                let Node::Lam {
                    name,
                    domain: Some(d),
                    body,
                    ..
                } = self.t.node(at.node).clone()
                else {
                    return State::Return(self.unknown);
                };
                let domain = Clo { node: d, ..at };
                let from = self.t.locals.len() as u32;
                let v = self.t.local(&name, Some(domain));
                let env = self.t.bind(at.env, v, None);
                self.frames.push(Frame::LamBody { at, domain, from });
                State::Infer(Clo { node: body, env })
            }
            Frame::LamBody { at, domain, from } => {
                let Node::Lam { name, usage, .. } = self.t.node(at.node).clone() else {
                    return State::Return(self.unknown);
                };
                if self.t.mentions(ty, from) {
                    let message = "the type of a function whose result type uses its parameter";
                    return State::Return(self.undecided(message, at.node));
                }
                // `domain --> ty`, with both as variables of a new environment.
                let env = self.t.bind(NIL, Value::Is(domain), None);
                let env = self.t.bind(env, Value::Is(ty), None);
                let (d, c) = (self.t.code.add(Node::Var(1)), self.t.code.add(Node::Var(1)));
                let node = self.t.code.add(Node::Pi {
                    name,
                    usage,
                    domain: d,
                    codomain: c,
                });
                State::Return(Clo { node, env })
            }
            Frame::Domain { at, goal } => self.function(at, goal),
            Frame::BetaDomain { lam, call } => {
                let Node::Lam {
                    domain: Some(d), ..
                } = *self.t.node(lam.node)
                else {
                    return State::Return(self.unknown);
                };
                let d = Clo { node: d, ..lam };
                let arg = Clo {
                    node: call.args[call.next],
                    env: call.env,
                };
                self.frames.push(Frame::BetaArgument {
                    lam,
                    call,
                    ty: Some(d),
                });
                State::Check(arg, d)
            }
            Frame::BetaArgument { lam, call, ty: own } => {
                let Node::Lam { body, .. } = *self.t.node(lam.node) else {
                    return State::Return(self.unknown);
                };
                let arg = Value::Is(Clo {
                    node: call.args[call.next],
                    env: call.env,
                });
                let env = self.t.bind(lam.env, arg, own.or(Some(ty)));
                let call = Call {
                    next: call.next + 1,
                    ..call
                };
                let body = Clo { node: body, env };
                if call.next == call.args.len() {
                    return State::Infer(body);
                }
                self.call(body, call)
            }
            Frame::Function { call } => self.next_argument(call, ty),
            Frame::Argument { call, codomain } => {
                let arg = Value::Is(Clo {
                    node: call.args[call.next],
                    env: call.env,
                });
                let env = self.t.bind(codomain.env, arg, None);
                let call = Call {
                    next: call.next + 1,
                    ..call
                };
                self.next_argument(call, Clo { env, ..codomain })
            }
            Frame::FirstOperand { op, call } => {
                let second = Clo {
                    node: call.args[1],
                    env: call.env,
                };
                self.frames.push(Frame::SecondOperand {
                    op,
                    call,
                    first: ty,
                });
                State::Infer(second)
            }
            Frame::SecondOperand { op, call, first } => {
                State::Return(self.operator(op, &call, first, ty))
            }
            Frame::Literal { call, first } => {
                let first = first.unwrap_or(ty);
                if let Some(state) = self.element(&call, first, ty) {
                    return state;
                }
                let call = Call {
                    next: call.next + 1,
                    ..call
                };
                self.literal(call, Some(first))
            }
            Frame::Indexed { call } => self.indexed(call, ty),
            Frame::Elements { call, element } => {
                let call = Call {
                    next: call.next + 1,
                    ..call
                };
                self.elements(call, element)
            }
            Frame::ArrayCall {
                call,
                function,
                mut types,
            } => {
                types.push(ty);
                self.array_call(call, function, types)
            }
            Frame::Scrutinee { at, goal } => self.scrutinee(at, goal, ty),
            Frame::Case(c) => self.next_case(c, ty),
        }
    }

    /// `f` has type `ty`, with the arguments before `call.next` applied.
    fn next_argument(&mut self, call: Call, ty: Clo) -> State {
        let Some(&arg) = call.args.get(call.next) else {
            return State::Return(ty);
        };
        let w = self.t.whnf(ty);
        if let Head::Pi(pi) = w.head
            && let Node::Pi {
                domain, codomain, ..
            } = *self.t.node(pi.node)
        {
            let arg = Clo {
                node: arg,
                env: call.env,
            };
            let codomain = Clo {
                node: codomain,
                env: pi.env,
            };
            self.frames.push(Frame::Argument { call, codomain });
            let domain = Clo {
                node: domain,
                env: pi.env,
            };
            return State::Check(arg, domain);
        }
        if w.head == Head::Unknown {
            return State::Return(self.unknown);
        }
        let ty = self.t.show(ty);
        let n = call.next + 1;
        let message = format!("the argument {n} is given to a value of type `{ty}`");
        State::Return(match self.is_open(&w) {
            true => self.undecided(message, arg),
            false => self.wrong(message, arg),
        })
    }

    /// The operators as the interpreter runs them: both operands have one
    /// type (`sophialang_eval`).
    fn operator(&mut self, op: &str, call: &Call, a: Clo, b: Clo) -> Clo {
        let is_comparison = COMPARISONS.contains(&op);
        let result = |m: &mut Self| match (is_comparison, op) {
            (true, _) => m.t.builtin("Bool"),
            (_, "/") => m.t.builtin("Float64"),
            _ => a,
        };
        let (x, y) = (self.t.whnf(a), self.t.whnf(b));
        if x.head == Head::Unknown || y.head == Head::Unknown {
            return match is_comparison {
                true => self.t.builtin("Bool"),
                false => self.unknown,
            };
        }
        let numbers = ["Int64", "UInt64", "Float64"].map(builtin);
        let ordered = ["Char", "String", "Bool"].map(builtin);
        let equality = matches!(op, "==" | "!=");
        // Whether the operator takes this type: `None` is not decided.
        let takes = |m: &Self, w: &Whnf| match w.head {
            _ if m.is_open(w) => None,
            Head::Nominal(d) if numbers.contains(&d) => Some(true),
            Head::Nominal(d) if ordered.contains(&d) => Some(is_comparison),
            // Element by element; a method may take it for another operator.
            Head::Nominal(d) if ARRAYS.map(builtin).contains(&d) => equality.then_some(true),
            // Its structure is compared. A method may take it for another
            // operator, and a struct, or a type that is a parameter.
            Head::Ref(d) if m.t.kinds.get(&d) == Some(&Kind::Data) => equality.then_some(true),
            Head::Nominal(_) | Head::Local(_) => None,
            _ => Some(false),
        };
        let shown = [a, b].map(|t| self.t.show(t));
        let message = format!("`{op}` on `{}` and `{}`", shown[0], shown[1]);
        match (takes(self, &x), takes(self, &y)) {
            (Some(true), Some(true)) => match self.t.same(a, b, false) {
                Same::Yes if equality && !self.comparable(a) => self.undecided(
                    format!("{message}: not every value in it can be compared"),
                    call.node,
                ),
                Same::Yes => result(self),
                Same::No => {
                    self.wrong(message, call.node);
                    result(self)
                }
                Same::Unsure => self.undecided(message, call.node),
            },
            (None, _) | (_, None) => {
                self.undecided(format!("{message} needs dispatch (B-131)"), call.node)
            }
            _ => self.wrong(message, call.node),
        }
    }

    /// Whether the interpreter can compare any two values of a type: there is
    /// no function, no struct and no value of a hidden type inside.
    fn comparable(&mut self, ty: Clo) -> bool {
        let mut seen: HashSet<Digest> = HashSet::new();
        let mut work = vec![ty];
        while let Some(ty) = work.pop() {
            let w = self.t.whnf(ty);
            if !self.t.tick(1 + w.args.len()) {
                return false;
            }
            match w.head {
                Head::Nominal(d) if COMPARED.map(builtin).contains(&d) => {}
                Head::Nominal(d) if ARRAYS.map(builtin).contains(&d) => work.extend(w.args),
                Head::Ref(d) if self.t.kinds.get(&d) == Some(&Kind::Data) => {
                    work.extend(w.args);
                    if !seen.insert(d) {
                        continue;
                    }
                    for (_, con) in self.family(d).iter().flat_map(|f| f.iter()) {
                        // Its parameters are looked at where they are given.
                        let results = self.result(*con).1;
                        let given = |m: &Self, left: u32| {
                            results
                                .iter()
                                .any(|r| matches!(m.t.node(*r), Node::Var(i) if *i == left))
                        };
                        let int = self.t.builtin("Int64");
                        let (mut node, mut env) = (con.node, con.env);
                        let mut left = self.arity(node);
                        while let Node::Pi {
                            usage,
                            domain,
                            codomain,
                            ..
                        } = *self.t.node(node)
                        {
                            left -= 1;
                            let domain = Clo { node: domain, env };
                            if usage != Usage::Zero {
                                work.push(domain);
                            }
                            let v = match given(self, left) {
                                true => Value::Is(int),
                                false => self.t.local("_", Some(domain)),
                            };
                            env = self.t.bind(env, v, None);
                            node = codomain;
                        }
                    }
                }
                _ => return false,
            }
        }
        true
    }

    fn arity(&self, mut node: NodeId) -> u32 {
        let mut n = 0;
        while let Node::Pi { codomain, .. } = self.t.node(node) {
            node = *codomain;
            n += 1;
        }
        n
    }

    fn scrutinee(&mut self, at: Clo, goal: Option<Clo>, ty: Clo) -> State {
        let Node::Match {
            scrutinee,
            data,
            motive,
            cases,
        } = self.t.node(at.node).clone()
        else {
            return State::Return(self.unknown);
        };
        let w = self.t.whnf(ty);
        if w.head == Head::Unknown {
            return State::Return(self.unknown);
        }
        if motive.is_some() {
            return State::Return(self.undecided("a `match` with a written motive", at.node));
        }
        let found = match w.head {
            Head::Ref(d) | Head::Nominal(d) => Some(d),
            _ => None,
        };
        let family = found.and_then(|d| self.family(d));
        let Some(family) = family else {
            let message = format!("a `match` on a value of type `{}`", self.t.show(ty));
            return State::Return(
                match self.is_open(&w) || matches!(w.head, Head::Nominal(_)) {
                    true if !found.is_some_and(|d| is_builtin_type(&d)) || self.is_any(&w) => {
                        self.undecided(message, at.node)
                    }
                    _ => self.wrong(message, at.node),
                },
            );
        };
        if let Some(d) = data
            && let w = self.t.whnf(Clo { node: d, ..at })
            && !matches!(w.head, Head::Ref(d) | Head::Nominal(d) if Some(d) == found)
        {
            let (d, ty) = (self.t.show(Clo { node: d, ..at }), self.t.show(ty));
            let message = format!("a `match` on `{d}`, with a value of type `{ty}`");
            return State::Return(match self.is_open(&w) {
                true => self.undecided(message, at.node),
                false => self.wrong(message, at.node),
            });
        }
        let covered: HashSet<usize> = cases.iter().map(|c| c.constructor as usize).collect();
        let missing: Vec<String> = family
            .iter()
            .enumerate()
            .filter(|(i, _)| !covered.contains(i))
            .map(|(_, (n, _))| format!("`{n}`"))
            .collect();
        if !missing.is_empty() {
            let message = format!("the `match` has no case for {}", missing.join(", "));
            // An indexed type may rule a constructor out.
            if self.is_indexed(&family) {
                self.undecided(message, at.node);
            } else {
                self.wrong(message, at.node);
            }
        }
        // In a case the matched variable stands for that constructor only.
        let on = Clo {
            node: scrutinee,
            ..at
        };
        if let Head::Local(l) = self.t.whnf(on).head {
            self.t.locals[l as usize].matched = true;
        }
        let frame = CaseFrame {
            at,
            goal,
            next: 0,
            family,
            args: w.args,
            from: 0,
        };
        self.next_case(frame, self.unknown)
    }

    /// Whether some constructor gives the type with something else than its
    /// own parameters.
    fn is_indexed(&self, family: &[(String, Clo)]) -> bool {
        family.iter().any(|(_, c)| {
            let mut seen = Vec::new();
            self.result(*c).1.into_iter().any(|a| match self.t.node(a) {
                Node::Var(i) if !seen.contains(i) => {
                    seen.push(*i);
                    false
                }
                _ => true,
            })
        })
    }

    fn next_case(&mut self, mut f: CaseFrame, ty: Clo) -> State {
        if f.next > 0 && f.goal.is_none() {
            // The first case gives the type of the others.
            let open = ty == self.unknown;
            f.goal = Some(if !open && self.t.mentions(ty, f.from) {
                let message = "the type of a `match` whose first case's type uses its fields";
                self.undecided(message, f.at.node)
            } else {
                ty
            });
        }
        loop {
            let Node::Match { cases, .. } = self.t.node(f.at.node) else {
                return State::Return(self.unknown);
            };
            let Some(case) = cases.get(f.next).cloned() else {
                return State::Return(match f.goal {
                    Some(goal) => goal,
                    None => self.undecided("the type of a `match` without cases", f.at.node),
                });
            };
            f.next += 1;
            f.from = self.t.locals.len() as u32;
            let Some(env) = self.fields(&f, case.constructor, &case.names, case.body) else {
                continue;
            };
            let body = Clo {
                node: case.body,
                env,
            };
            let goal = f.goal;
            self.frames.push(Frame::Case(f));
            return match goal {
                Some(goal) => State::Check(body, goal),
                None => State::Infer(body),
            };
        }
    }

    /// Binds a case's variables. `None` when this checker cannot say what
    /// they are.
    fn fields(
        &mut self,
        f: &CaseFrame,
        constructor: u32,
        names: &[String],
        body: NodeId,
    ) -> Option<Env> {
        let Some((_, con)) = f.family.get(constructor as usize) else {
            self.undecided("a case for no constructor", body);
            return None;
        };
        let con = *con;
        let (_, results) = self.result(con);
        // A parameter that the constructor's result names, `A` in `List(A)`,
        // is the matched type's argument. What else stands there must be
        // equal to it.
        let mut known: Vec<Option<Clo>> = vec![None; names.len()];
        let mut equal: Vec<(NodeId, Clo)> = Vec::new();
        for (r, arg) in results.into_iter().zip(&f.args) {
            let place = match *self.t.node(r) {
                Node::Var(i) => names.len().checked_sub(i as usize + 1),
                _ => None,
            };
            match place {
                Some(p) if known[p].is_none() => known[p] = Some(*arg),
                _ => equal.push((r, *arg)),
            }
        }
        let (mut node, mut inner, mut env) = (con.node, con.env, f.at.env);
        for (name, known) in names.iter().zip(known) {
            let Node::Pi {
                domain, codomain, ..
            } = *self.t.node(node)
            else {
                self.undecided("a case with another number of fields", body);
                return None;
            };
            let ty = Clo {
                node: domain,
                env: inner,
            };
            let v = match known {
                Some(arg) => Value::Is(arg),
                None => self.t.local(name, Some(ty)),
            };
            inner = self.t.bind(inner, v, Some(ty));
            env = self.t.bind(env, v, Some(ty));
            node = codomain;
        }
        if let Node::Pi { .. } = self.t.node(node) {
            self.undecided("a case with another number of fields", body);
            return None;
        }
        for (r, arg) in equal {
            let r = Clo {
                node: r,
                env: inner,
            };
            if self.t.same(r, arg, false) != Same::Yes {
                let message = "a case that says more about its type (an indexed `data`)";
                self.undecided(message, body);
                return None;
            }
        }
        Some(env)
    }
}
