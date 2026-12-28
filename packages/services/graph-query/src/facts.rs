//! The facts of a graph, schema `graph@1`:
//!
//! | relation | columns |
//! |---|---|
//! | `node(n, kind)` | a node and its kind |
//! | `label(n, text)` | what the UI calls it |
//! | `key(n, text)` | the source's own key (a path, for a folder) |
//! | `edge(from, to, kind)` | |
//! | `prop(n, name, text)` | a property that is text, a boolean or a time |
//! | `num(n, name, int)` | a property that is an integer |
//!
//! Properties of other sorts (floats, vectors, bytes, references, null) are
//! not offered. Facts hold only what a source shows of a node: a secret is
//! never a property, and a source's connection is not in its graph.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use moonkale_core::{Edge, EdgeKind, Node, NodeId, NodeKind, Value};
use sophia_datalog::ir::{Sort, Val};
use sophia_datalog::{Error, Relations, Schema};
use sophia_hash::Digest;

type Tuple = Vec<Val>;

/// The relations of `graph@1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Graph {
    Node,
    Label,
    Key,
    Edge,
    Prop,
    Num,
}

impl Schema for Graph {
    const ALL: &'static [Graph] = &[
        Graph::Node,
        Graph::Label,
        Graph::Key,
        Graph::Edge,
        Graph::Prop,
        Graph::Num,
    ];

    fn name(self) -> &'static str {
        match self {
            Graph::Node => "node",
            Graph::Label => "label",
            Graph::Key => "key",
            Graph::Edge => "edge",
            Graph::Prop => "prop",
            Graph::Num => "num",
        }
    }

    fn sorts(self) -> &'static [Sort] {
        use Sort::*;
        match self {
            Graph::Node | Graph::Label | Graph::Key => &[Id, Text],
            Graph::Edge => &[Id, Id, Text],
            Graph::Prop => &[Id, Text, Text],
            Graph::Num => &[Id, Text, Int],
        }
    }

    fn access_columns(self) -> &'static [usize] {
        &[0, 1]
    }

    /// All nodes of a kind, and all values of a property's name.
    fn wide(self, col: usize) -> bool {
        matches!((self, col), (Graph::Node | Graph::Prop | Graph::Num, 1))
    }

    fn prefix_column(self) -> Option<usize> {
        matches!(self, Graph::Label | Graph::Key).then_some(1)
    }
}

/// A node's id as the engine's: its 16 bytes and 16 zeros, so no two nodes
/// share one and it can be read back.
fn id_of(node: NodeId) -> Val {
    let mut bytes = [0; 32];
    bytes[..16].copy_from_slice(node.0.as_bytes());
    Val::Id(Digest::from_slice(&bytes).expect("32 bytes"))
}

/// The node an id stands for, if [`id_of`] could have made it.
pub(crate) fn node_of(id: &Digest) -> Option<NodeId> {
    let bytes = id.as_bytes();
    if bytes[16..].iter().any(|b| *b != 0) {
        return None;
    }
    let text: String = bytes[..16].iter().map(|b| format!("{b:02x}")).collect();
    text.parse().ok()
}

fn node_kind(kind: &NodeKind) -> String {
    match kind {
        NodeKind::Custom(s) => s.clone(),
        k => format!("{k:?}"),
    }
}

fn edge_kind(kind: &EdgeKind) -> String {
    match kind {
        EdgeKind::Custom(s) => s.clone(),
        k => format!("{k:?}"),
    }
}

/// One relation's tuples, with an index for each column that is asked for.
#[derive(Default)]
struct Rel {
    tuples: Vec<Tuple>,
    by: [OnceCell<HashMap<Val, Vec<usize>>>; 2],
    sorted: OnceCell<BTreeMap<String, Vec<usize>>>,
}

impl Rel {
    fn pick(&self, at: Option<&Vec<usize>>) -> Vec<Tuple> {
        at.map_or_else(Vec::new, |at| {
            at.iter().map(|&i| self.tuples[i].clone()).collect()
        })
    }
}

/// The facts of one graph. A relation is made when a query first reads it:
/// over a large graph making them costs more than most queries, and a query
/// reads few of the six.
pub(crate) struct Facts<'a> {
    /// Each node once.
    nodes: Vec<&'a Node>,
    edges: &'a [Edge],
    rels: [OnceCell<Rel>; 6],
}

impl<'a> Facts<'a> {
    pub(crate) fn new(nodes: &'a [Node], edges: &'a [Edge]) -> Facts<'a> {
        let mut seen = HashSet::with_capacity(nodes.len());
        Facts {
            nodes: nodes.iter().filter(|n| seen.insert(n.id)).collect(),
            edges,
            rels: Default::default(),
        }
    }

    fn rel(&self, relation: Graph) -> &Rel {
        self.rels[relation as usize].get_or_init(|| Rel {
            tuples: self.tuples(relation),
            ..Rel::default()
        })
    }

    fn tuples(&self, relation: Graph) -> Vec<Tuple> {
        let text = |s: &str| Val::Text(s.to_string());
        let of_each = |column: &dyn Fn(&Node) -> Val| {
            self.nodes
                .iter()
                .map(|n| vec![id_of(n.id), column(n)])
                .collect()
        };
        match relation {
            Graph::Node => of_each(&|n| Val::Text(node_kind(&n.kind))),
            Graph::Label => of_each(&|n| text(&n.label)),
            Graph::Key => of_each(&|n| text(&n.native_key)),
            Graph::Prop | Graph::Num => {
                let mut tuples = Vec::new();
                for n in &self.nodes {
                    for (name, value) in &n.props {
                        let (of, value) = match value {
                            Value::Text(s) => (Graph::Prop, text(s)),
                            Value::Bool(_) | Value::DateTime(_) => {
                                (Graph::Prop, text(&value.to_string()))
                            }
                            Value::Int(i) => (Graph::Num, Val::Int(*i)),
                            _ => continue,
                        };
                        if of == relation {
                            tuples.push(vec![id_of(n.id), text(name), value]);
                        }
                    }
                }
                tuples
            }
            Graph::Edge => {
                // An edge to a node that is not listed (a cut graph) is no
                // fact: its end would have no `node`, `label` or `key`.
                let listed: HashSet<NodeId> = self.nodes.iter().map(|n| n.id).collect();
                let mut seen = HashSet::new();
                self.edges
                    .iter()
                    .filter(|e| listed.contains(&e.from) && listed.contains(&e.to))
                    .filter(|e| seen.insert((e.from, e.to, &e.kind)))
                    .map(|e| vec![id_of(e.from), id_of(e.to), Val::Text(edge_kind(&e.kind))])
                    .collect()
            }
        }
    }
}

impl Relations for Facts<'_> {
    type Schema = Graph;
    type Error = Error;

    fn probe(&self, relation: Graph, col: usize, key: &Val) -> Result<Vec<Tuple>, Error> {
        let rel = self.rel(relation);
        let index = rel.by[col].get_or_init(|| {
            let mut index: HashMap<Val, Vec<usize>> = HashMap::new();
            for (i, t) in rel.tuples.iter().enumerate() {
                index.entry(t[col].clone()).or_default().push(i);
            }
            index
        });
        Ok(rel.pick(index.get(key)))
    }

    fn scan(&self, relation: Graph) -> Result<Vec<Tuple>, Error> {
        Ok(self.rel(relation).tuples.clone())
    }

    fn prefix(&self, relation: Graph, prefix: &str) -> Result<Vec<Tuple>, Error> {
        let rel = self.rel(relation);
        let sorted = rel.sorted.get_or_init(|| {
            let mut sorted: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for (i, t) in rel.tuples.iter().enumerate() {
                if let Val::Text(s) = &t[1] {
                    sorted.entry(s.clone()).or_default().push(i);
                }
            }
            sorted
        });
        Ok(sorted
            .range(prefix.to_string()..)
            .take_while(|(s, _)| s.starts_with(prefix))
            .flat_map(|(_, at)| at.iter().map(|&i| rel.tuples[i].clone()))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_id_is_read_back_and_other_ids_are_none() {
        let node = NodeId::fresh("x");
        let Val::Id(d) = id_of(node) else {
            unreachable!()
        };
        assert_eq!(node_of(&d), Some(node));
        assert_eq!(node_of(&Digest::of(b"x")), None);
    }
}
