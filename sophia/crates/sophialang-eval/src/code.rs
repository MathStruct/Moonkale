//! Definitions as a flat list of nodes. Declared types and motives are
//! dropped. See `sophialang_eval.md`.

use sophia_hash::Digest;
use sophialang_core::methods::{Ty, bounds, constructed};
use sophialang_core::prims::{self, Prim};
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::{is_builtin_type, is_sort};
use sophialang_core::{Body, Definition, Definitions, Kind, Lit, Term, Usage};

use crate::ops::Op;

/// Whether an argument is dropped before the program runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Erasure {
    Kept,
    /// It is a type.
    Type,
    /// It is something else, or it is not known what.
    Other,
}

impl Erasure {
    fn of(usage: Usage, ty: Option<&Term>) -> Erasure {
        match (usage, ty) {
            (Usage::Zero, Some(t)) if is_sort(t) => Erasure::Type,
            (Usage::Zero, _) => Erasure::Other,
            _ => Erasure::Kept,
        }
    }
}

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
    /// A primitive of the table of operations.
    Prim(&'static Prim),
    Lam {
        erased: Erasure,
        body: NodeId,
    },
    App {
        head: NodeId,
        args: Vec<NodeId>,
    },
    Let {
        erased: Erasure,
        value: NodeId,
        body: NodeId,
    },
    Match {
        scrutinee: NodeId,
        of: Matched,
        cases: Vec<CaseCode>,
    },
    Lit(Lit),
    /// A struct or a generic function.
    Nominal(Digest),
    /// `Int64`.
    BuiltIn(Digest),
    /// The type of types.
    Type,
    /// A type that a run does not look into.
    OtherType,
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

/// A constructor, or a struct's: its name and, for each argument, whether
/// it is erased.
#[derive(Debug, Clone)]
pub(crate) struct Constructor {
    pub name: String,
    /// How many of the arguments are a struct's type parameters. They come
    /// first, and with these alone the call is the type: `Dual(Float64)`.
    pub params: usize,
    pub erased: Vec<Erasure>,
    /// The type of what it makes, as a value says it.
    pub makes: Ty,
    /// The bounds of its type parameters, by their places.
    pub bounds: Vec<(usize, Ty)>,
}

/// A loaded definition.
#[derive(Debug)]
pub(crate) enum Global {
    Term(NodeId),
    /// A `data`, or a struct with its one constructor.
    Data(Vec<Constructor>),
    /// An abstract type: a type, and nothing makes a value of it.
    Abstract,
    NoValue(&'static str),
}

#[derive(Debug, Default)]
pub(crate) struct Code {
    pub nodes: Vec<Node>,
    /// The first node of each compiled definition, in rising order.
    owners: Vec<(NodeId, Digest)>,
}

impl Code {
    pub fn global(
        &mut self,
        defs: &dyn Definitions,
        id: Digest,
        def: &Definition,
        group: &[Digest],
    ) -> Global {
        match (&def.body, def.kind) {
            (Body::Constructors(cs), _) => Global::Data(
                cs.iter()
                    .map(|c| Constructor {
                        name: c.name.clone(),
                        params: 0,
                        erased: parameters(&c.ty),
                        makes: constructed(defs, &c.ty, group),
                        bounds: bounds(defs, &c.ty, group),
                    })
                    .collect(),
            ),
            (Body::Term(t), _) => {
                self.owners.push((self.nodes.len() as NodeId, id));
                let root = self.compile(t, group);
                self.erase_by_type(root, def.ty.as_ref());
                Global::Term(root)
            }
            (Body::Fields(_), _) => {
                let ty = def.struct_constructor(id).unwrap_or_default();
                Global::Data(vec![Constructor {
                    name: "struct".into(),
                    params: def.type_parameters().len(),
                    erased: parameters(&ty),
                    makes: constructed(defs, &ty, group),
                    bounds: bounds(defs, &ty, group),
                }])
            }
            (_, Kind::Abstract) => Global::Abstract,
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
            if by_type != Erasure::Kept {
                *erased = by_type;
            }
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
                Term::Lam {
                    binder,
                    domain,
                    body,
                } => Node::Lam {
                    erased: Erasure::of(binder.usage, domain.as_deref()),
                    body: child(self, body),
                },
                Term::App(head, args) => Node::App {
                    head: child(self, head),
                    args: args.iter().map(|a| child(self, a)).collect(),
                },
                Term::Let {
                    binder,
                    ty,
                    value,
                    body,
                } => Node::Let {
                    erased: Erasure::of(binder.usage, ty.as_deref()),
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
                Term::Type(_) => Node::Type,
                Term::Pi { .. } | Term::Prop => Node::OtherType,
                Term::Lit(l) => Node::Lit(l.clone()),
                Term::Prim(p) => primitive(p),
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

fn primitive(name: &str) -> Node {
    if let Some(p) = prims::prim(name) {
        return Node::Prim(p);
    }
    Node::NotYet(match prims::UNSTATED.iter().find(|(n, _)| *n == name) {
        Some((_, why)) => format!("the primitive `{name}` ({why})"),
        None => format!("the primitive `{name}`, which the table of operations does not list,"),
    })
}

fn nominal(id: &Digest) -> Node {
    if let Some(op) = Op::ALL.into_iter().find(|op| builtin(op.name()) == *id) {
        return Node::Op(op);
    }
    if is_builtin_type(id) {
        return Node::BuiltIn(*id);
    }
    Node::Nominal(*id)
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
            Term::Nominal(id) if !is_builtin_type(id) => return Matched::Data(*id),
            _ => return Matched::Unknown,
        }
    }
}

/// For each argument that a term of this type takes, whether it is erased.
fn parameters(mut ty: &Term) -> Vec<Erasure> {
    let mut out = Vec::new();
    while let Term::Pi {
        binder,
        domain,
        codomain,
    } = ty
    {
        out.push(Erasure::of(binder.usage, Some(domain)));
        ty = codomain;
    }
    out
}
