//! Where in a definition something is: the part, and the way down its term.
//! See `path.md`.

/// Which term of a definition.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Part {
    /// The definition as a whole; it has no term.
    #[default]
    Definition,
    /// The declared type.
    Type,
    /// The body of a function, constant or test.
    Body,
    Constructor(u32),
    Field(u32),
    /// The head of a rule.
    Head,
    Premise(u32),
}

/// A node of one of a definition's terms, or the definition itself. It names
/// no line and no spelling, so it holds for the source and for the stored
/// definition alike.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct TermPath {
    pub part: Part,
    /// From the part's term down: each the index of a child, in the order of
    /// [`Term::children`](crate::Term::children).
    pub steps: Vec<u32>,
}

impl TermPath {
    pub fn of(part: Part) -> Self {
        TermPath {
            part,
            steps: Vec::new(),
        }
    }
}
