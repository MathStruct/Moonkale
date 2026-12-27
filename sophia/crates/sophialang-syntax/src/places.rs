//! The source range of every node of an item's terms, kept beside them and
//! never inside, so no id can change. See `places.md`.

use sophialang_core::{Part, TermPath};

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
    /// The term of each part.
    parts: Vec<(Part, u32)>,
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

    pub(crate) fn part(&mut self, part: Part, node: u32) {
        self.parts.push((part, node));
    }

    /// The range of the node at `path`, or of the nearest one above it that
    /// is written; `None` if nothing of its part is.
    pub fn find(&self, path: &TermPath) -> Option<Span> {
        let (_, mut at) = *self.parts.iter().find(|p| p.0 == path.part)?;
        for step in &path.steps {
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
