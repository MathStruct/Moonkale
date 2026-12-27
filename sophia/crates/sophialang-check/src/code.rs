//! Definitions as a flat list of nodes, types included. See
//! `sophialang_check.md`.

use sophia_hash::Digest;
use sophialang_core::{Lit, Term, Usage};

/// An index into [`Code::nodes`].
pub(crate) type NodeId = u32;

#[derive(Debug, Clone)]
pub(crate) enum Node {
    Var(u32),
    Ref(Digest),
    Nominal(Digest),
    Con {
        ty: NodeId,
        index: u32,
    },
    Lam {
        name: String,
        usage: Usage,
        domain: Option<NodeId>,
        body: NodeId,
    },
    App {
        head: NodeId,
        args: Vec<NodeId>,
    },
    Pi {
        name: String,
        usage: Usage,
        domain: NodeId,
        codomain: NodeId,
    },
    Let {
        name: String,
        ty: Option<NodeId>,
        value: NodeId,
        body: NodeId,
    },
    Match {
        scrutinee: NodeId,
        data: Option<NodeId>,
        motive: Option<NodeId>,
        cases: Vec<CaseCode>,
    },
    Type(u32),
    Prop,
    Lit(Lit),
    Prim(String),
    Hole(NodeId),
    Unresolved(String),
    Unsafe(NodeId),
    /// The type of something that was reported already. It fits everything.
    Unknown,
}

#[derive(Debug, Clone)]
pub(crate) struct CaseCode {
    pub constructor: u32,
    pub names: Vec<String>,
    pub body: NodeId,
}

#[derive(Debug, Default)]
pub(crate) struct Code {
    pub nodes: Vec<Node>,
    /// The parent of a node, and which child it is (`Term::children`).
    parents: Vec<Option<(NodeId, u32)>>,
}

impl Code {
    pub fn add(&mut self, node: Node) -> NodeId {
        self.nodes.push(node);
        self.parents.push(None);
        (self.nodes.len() - 1) as NodeId
    }

    /// The child numbers from the compiled term down to a node.
    pub fn path(&self, mut node: NodeId) -> Vec<u32> {
        let mut out = Vec::new();
        while let Some((parent, child)) = self.parents[node as usize] {
            out.push(child);
            node = parent;
        }
        out.reverse();
        out
    }

    /// Compiles with a list of work instead of recursion: any depth.
    pub fn compile(&mut self, t: &Term, group: &[Digest]) -> NodeId {
        let root = self.add(Node::Unknown);
        let mut work = vec![(t, root)];
        while let Some((t, at)) = work.pop() {
            let mut count = 0;
            let mut child = |code: &mut Code, t| {
                let n = code.add(Node::Unknown);
                code.parents[n as usize] = Some((at, count));
                count += 1;
                work.push((t, n));
                n
            };
            let node = match t {
                Term::Var(i) => Node::Var(*i),
                Term::Ref(d) => Node::Ref(*d),
                Term::Member(k) => match group.get(*k as usize) {
                    Some(d) => Node::Ref(*d),
                    None => Node::Unresolved(format!("@member({k})")),
                },
                Term::Draft(k) => Node::Unresolved(format!("@draft({k})")),
                Term::Nominal(id) => Node::Nominal(*id),
                Term::Con { ty, index } => Node::Con {
                    ty: child(self, ty),
                    index: *index,
                },
                Term::Lam {
                    binder,
                    domain,
                    body,
                } => Node::Lam {
                    name: binder.name.clone(),
                    usage: binder.usage,
                    domain: domain.as_ref().map(|d| child(self, d)),
                    body: child(self, body),
                },
                Term::App(head, args) => Node::App {
                    head: child(self, head),
                    args: args.iter().map(|a| child(self, a)).collect(),
                },
                Term::Pi {
                    binder,
                    domain,
                    codomain,
                } => Node::Pi {
                    name: binder.name.clone(),
                    usage: binder.usage,
                    domain: child(self, domain),
                    codomain: child(self, codomain),
                },
                Term::Let {
                    binder,
                    ty,
                    value,
                    body,
                } => Node::Let {
                    name: binder.name.clone(),
                    ty: ty.as_ref().map(|t| child(self, t)),
                    value: child(self, value),
                    body: child(self, body),
                },
                Term::Match {
                    scrutinee,
                    data,
                    motive,
                    cases,
                } => Node::Match {
                    scrutinee: child(self, scrutinee),
                    data: data.as_ref().map(|d| child(self, d)),
                    motive: motive.as_ref().map(|m| child(self, m)),
                    cases: cases
                        .iter()
                        .map(|c| CaseCode {
                            constructor: c.constructor,
                            names: c.binders.iter().map(|b| b.name.clone()).collect(),
                            body: child(self, &c.body),
                        })
                        .collect(),
                },
                Term::Type(n) => Node::Type(*n),
                Term::Prop => Node::Prop,
                Term::Lit(l) => Node::Lit(l.clone()),
                Term::Prim(p) => Node::Prim(p.clone()),
                Term::Hole(t) => Node::Hole(child(self, t)),
                Term::Unresolved(p) => Node::Unresolved(p.join(".")),
                Term::Unsafe(_, t) => Node::Unsafe(child(self, t)),
            };
            self.nodes[at as usize] = node;
        }
        root
    }
}
