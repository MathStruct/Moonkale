//! The source range of every node of an item's terms, kept beside them and
//! never inside, so no id can change. See `places.md`.

use sophialang_core::Place;

use crate::diagnostic::Span;

/// A node: its range, and its children in the order of `Term::children`.
/// Nodes are numbers in one list, so any depth drops without recursion.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    span: Span,
    children: Vec<u32>,
}

/// Where the nodes of one item's definition are written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// The item as a whole.
    item: Span,
    nodes: Vec<Node>,
    /// The node of each of the definition's terms, as `Definition::terms`
    /// lists them.
    parts: Vec<u32>,
}

impl Places {
    pub(crate) fn new(item: Span) -> Self {
        Places {
            item,
            ..Places::default()
        }
    }

    /// Adds a node and returns its number.
    pub(crate) fn node(&mut self, span: Span, children: Vec<u32>) -> u32 {
        self.nodes.push(Node { span, children });
        (self.nodes.len() - 1) as u32
    }

    /// The next of the definition's terms.
    pub(crate) fn part(&mut self, node: u32) {
        self.parts.push(node);
    }

    /// The range of the node at `place`, or of the nearest one above it
    /// that is written; `None` if the definition has no such term.
    pub fn find(&self, place: &Place) -> Option<Span> {
        let mut at = *self.parts.get(place.part)?;
        for step in &place.path {
            match self.nodes[at as usize].children.get(*step as usize) {
                Some(child) => at = *child,
                None => break,
            }
        }
        Some(self.nodes[at as usize].span)
    }

    /// The range of the item.
    pub fn item(&self) -> Span {
        self.item
    }
}

#[cfg(test)]
mod tests {
    use sophialang_core::Term;

    use crate::{Limits, elaborate_files, parse_file};

    /// The nodes mirror the definition's terms: every term has the children
    /// `Term::children` says it has, so a `Place` leads to the same node in
    /// both.
    #[test]
    fn the_nodes_mirror_the_terms() {
        let text = "namespace m
data N :: Type
    z :: N
    s :: N --> N
end
struct P
    a::Int64
end
relation r :: N --> Prop
rule r_z(x) = r(N.z)
rule r_s(x) = r(N.s(x)) :- r(x)
function f(n::N, k)::Int64
    let y = k + 1
    let w::Int64 = y
    match n :: N
        z => w
        s(m) => f(m, x -> x)(1)
    end
    end
    end
end
const c::(x::Int64) -> Int64 = x -> x
";
        // `@index` is the one node whose term is more than it writes.
        let index = include_str!("../../../lang/std/index.sph");
        let files = [text, index]
            .map(|t| parse_file(t, Limits::default()).unwrap())
            .to_vec();
        for item in elaborate_files(files).unwrap() {
            let places = &item.places;
            let terms = item.item.definition().terms();
            assert_eq!(terms.len(), places.parts.len(), "{}", item.path);
            let mut work: Vec<(&Term, u32)> = terms.into_iter().zip(places.parts.clone()).collect();
            while let Some((term, node)) = work.pop() {
                let children = term.children();
                let nodes = &places.nodes[node as usize].children;
                assert_eq!(children.len(), nodes.len(), "{}: {term:?}", item.path);
                work.extend(children.into_iter().zip(nodes.clone()));
            }
        }
    }
}
