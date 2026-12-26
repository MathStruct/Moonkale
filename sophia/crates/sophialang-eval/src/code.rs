//! Definitions as a flat list of nodes. Types, motives and erased arguments'
//! types are dropped. See `sophialang_eval.md`.

use sophia_hash::Digest;
use sophialang_core::samples::builtin;
use sophialang_core::{Body, Definition, Kind, Lit, Term, Usage};

use crate::ops::Op;

/// An index into [`Code::nodes`].
pub(crate) type NodeId = u32;

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Var(u32),
    Global(Digest),
    Con {
        ty: Digest,
        index: u32,
    },
    Op(Op),
    Lam {
        erased: bool,
        body: NodeId,
    },
    App {
        head: NodeId,
        args: Vec<NodeId>,
    },
    Let {
        erased: bool,
        value: NodeId,
        body: NodeId,
    },
    Match {
        scrutinee: NodeId,
        of: Matched,
        cases: Vec<CaseCode>,
    },
    Lit(Lit),
    /// A type: it has no content at run time.
    Type,
    Hole,
    Unresolved(String),
    NotYet(String),
    Malformed(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Matched {
    Bool,
    Data(Digest),
    /// The term does not say.
    Unknown,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct CaseCode {
    pub constructor: u32,
    pub fields: usize,
    pub body: NodeId,
}

/// A constructor: its name and, for each argument, whether it is erased.
#[derive(Debug, Clone)]
pub(crate) struct Constructor {
    pub name: String,
    pub erased: Vec<bool>,
}

/// A loaded definition.
#[derive(Debug)]
pub(crate) enum Global {
    Term(NodeId),
    Data(Vec<Constructor>),
    Type,
    NoValue(&'static str),
}

#[derive(Debug, Default)]
pub(crate) struct Code {
    pub nodes: Vec<Node>,
    /// The first node of each compiled definition, in rising order.
    owners: Vec<(NodeId, Digest)>,
}

impl Code {
    pub fn global(&mut self, id: Digest, def: &Definition, group: &[Digest]) -> Global {
        match (&def.body, def.kind) {
            (Body::Constructors(cs), _) => Global::Data(
                cs.iter()
                    .map(|c| Constructor {
                        name: c.name.clone(),
                        erased: parameters(&c.ty),
                    })
                    .collect(),
            ),
            (Body::Term(t), _) => {
                self.owners.push((self.nodes.len() as NodeId, id));
                let root = self.compile(t, group);
                self.erase_by_type(root, def.ty.as_ref());
                Global::Term(root)
            }
            (_, Kind::Layout) => Global::Type,
            (_, kind) => Global::NoValue(kind.as_str()),
        }
    }

    /// Marks the parameters that the declared type erases. The signature
    /// decides: the text form stores the usage there, not on the function.
    fn erase_by_type(&mut self, mut node: NodeId, ty: Option<&Term>) {
        for by_type in ty.map(parameters).unwrap_or_default() {
            let Node::Lam { erased, body } = &mut self.nodes[node as usize] else {
                return;
            };
            *erased |= by_type;
            node = *body;
        }
    }

    /// The definition a node belongs to.
    pub fn owner(&self, node: NodeId) -> Option<Digest> {
        let after = self.owners.partition_point(|(first, _)| *first <= node);
        Some(self.owners.get(after.checked_sub(1)?)?.1)
    }

    /// Compiles with a list of work instead of recursion: any depth.
    pub fn compile(&mut self, t: &Term, group: &[Digest]) -> NodeId {
        let root = self.reserve();
        let mut work = vec![(t, root)];
        while let Some((t, at)) = work.pop() {
            let mut child = |code: &mut Code, t| {
                let n = code.reserve();
                work.push((t, n));
                n
            };
            let node = match t {
                Term::Var(i) => Node::Var(*i),
                Term::Ref(d) => Node::Global(*d),
                Term::Member(k) => match group.get(*k as usize) {
                    Some(d) => Node::Global(*d),
                    None => Node::Malformed("a group member that does not exist"),
                },
                Term::Draft(_) => Node::Malformed("a definition that has no id yet"),
                Term::Nominal(id) => nominal(id),
                Term::Con { ty, index } => match data_of(ty, group) {
                    Matched::Data(ty) => Node::Con { ty, index: *index },
                    Matched::Bool => Node::Malformed("a `Bool` that is not a literal"),
                    Matched::Unknown => Node::Malformed("a constructor of no data type"),
                },
                Term::Lam { binder, body, .. } => Node::Lam {
                    erased: binder.usage == Usage::Zero,
                    body: child(self, body),
                },
                Term::App(head, args) => Node::App {
                    head: child(self, head),
                    args: args.iter().map(|a| child(self, a)).collect(),
                },
                Term::Let {
                    binder,
                    value,
                    body,
                    ..
                } => Node::Let {
                    erased: binder.usage == Usage::Zero,
                    value: child(self, value),
                    body: child(self, body),
                },
                Term::Match {
                    scrutinee,
                    data,
                    cases,
                    ..
                } => Node::Match {
                    scrutinee: child(self, scrutinee),
                    of: data
                        .as_ref()
                        .map_or(Matched::Unknown, |d| data_of(d, group)),
                    cases: cases
                        .iter()
                        .map(|c| CaseCode {
                            constructor: c.constructor,
                            fields: c.binders.len(),
                            body: child(self, &c.body),
                        })
                        .collect(),
                },
                Term::Pi { .. } | Term::Type(_) | Term::Prop => Node::Type,
                Term::Lit(l) => Node::Lit(l.clone()),
                Term::Prim(p) => Node::NotYet(format!("the primitive `{p}`")),
                Term::Hole(_) => Node::Hole,
                Term::Unresolved(p) => Node::Unresolved(p.join(".")),
                // Without evidence it runs as written (SPEC-003 §7).
                Term::Unsafe(_, t) => {
                    work.push((t, at));
                    continue;
                }
            };
            self.nodes[at as usize] = node;
        }
        root
    }

    fn reserve(&mut self) -> NodeId {
        self.nodes.push(Node::Malformed("a node never filled"));
        (self.nodes.len() - 1) as NodeId
    }
}

fn nominal(id: &Digest) -> Node {
    if let Some(op) = Op::ALL.into_iter().find(|op| builtin(op.name()) == *id) {
        return Node::Op(op);
    }
    if let Some(name) = ["getindex", "length", "map"]
        .into_iter()
        .find(|n| builtin(n) == *id)
    {
        return Node::NotYet(format!("the built-in `{name}`"));
    }
    const TYPES: [&str; 9] = [
        "Any", "Bool", "Char", "Float64", "Int64", "Nothing", "Ptr", "String", "UInt64",
    ];
    if TYPES.iter().any(|n| builtin(n) == *id) {
        return Node::Type;
    }
    Node::NotYet(format!("the nominal entity {} (B-039)", id.short(12)))
}

/// The data type a type term names, whatever it is applied to.
fn data_of(mut t: &Term, group: &[Digest]) -> Matched {
    loop {
        t = match t {
            Term::App(head, _) => head,
            Term::Ref(d) => return Matched::Data(*d),
            Term::Member(k) => {
                return group
                    .get(*k as usize)
                    .map_or(Matched::Unknown, |d| Matched::Data(*d));
            }
            Term::Nominal(id) if *id == builtin("Bool") => return Matched::Bool,
            _ => return Matched::Unknown,
        }
    }
}

/// For each argument that a term of this type takes, whether it is erased.
fn parameters(mut ty: &Term) -> Vec<bool> {
    let mut out = Vec::new();
    while let Term::Pi {
        binder, codomain, ..
    } = ty
    {
        out.push(binder.usage == Usage::Zero);
        ty = codomain;
    }
    out
}
