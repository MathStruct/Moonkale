//! The query IR over the store's base relations (SPEC-007 §2, §3): the
//! [`Base`] relations, and `sophia-datalog`'s IR with them put in. See
//! `ir.md`.

use sophia_datalog::{Schema, ir as generic};

pub use sophia_datalog::ir::{Names, Output, Sort, Term, Val};

/// A predicate: a base relation, or one the query defines by rules
/// (numbered within the query).
pub type Pred = generic::Pred<Base>;
pub type Atom = generic::Atom<Base>;
pub type Literal = generic::Literal<Base>;
pub type Rule = generic::Rule<Base>;
pub type Select = generic::Select<Base>;
pub type Query = generic::Query<Base>;

/// The store's base relations (SPEC-007 §2): the extensional database every
/// backend answers through its access paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Base {
    /// `def(d, kind)`: a definition and its kind.
    Def,
    /// `refs(a, b)`: definition `a` references definition `b` directly.
    Refs,
    /// `name(path, target)`: a name and what it points at.
    Name,
    /// `member(n, d)`: `d` is a current member of nominal entity `n`'s relation.
    Member,
    /// `nominal(n, kind)`: a nominal entity and its kind.
    Nominal,
    /// `uses(d, n)`: definition `d` references nominal entity `n`.
    Uses,
    /// `annotation(a, kind, subject)`.
    Annotation,
    /// `fact(f, kind, subject)`.
    Fact,
}

impl Base {
    pub const ALL: [Base; 8] = [
        Base::Def,
        Base::Refs,
        Base::Name,
        Base::Member,
        Base::Nominal,
        Base::Uses,
        Base::Annotation,
        Base::Fact,
    ];

    /// The schema version: part of every query's identity, so a change to
    /// the base relations gives new query ids.
    pub const SCHEMA: &'static str = "store-base-v0";

    pub fn name(self) -> &'static str {
        match self {
            Base::Def => "def",
            Base::Refs => "refs",
            Base::Name => "name",
            Base::Member => "member",
            Base::Nominal => "nominal",
            Base::Uses => "uses",
            Base::Annotation => "annotation",
            Base::Fact => "fact",
        }
    }

    pub fn parse(s: &str) -> Option<Base> {
        Base::ALL.into_iter().find(|b| b.name() == s)
    }

    pub fn sorts(self) -> &'static [Sort] {
        use Sort::*;
        match self {
            Base::Def => &[Id, Text],
            Base::Refs => &[Id, Id],
            Base::Name => &[Text, Id],
            Base::Member => &[Id, Id],
            Base::Nominal => &[Id, Text],
            Base::Uses => &[Id, Id],
            Base::Annotation => &[Id, Text, Id],
            Base::Fact => &[Id, Text, Id],
        }
    }

    pub fn arity(self) -> usize {
        self.sorts().len()
    }
}

/// What the engine needs to know. The access columns are what `ReadTx`
/// offers on every backend (SPEC-007 §6).
impl Schema for Base {
    const ALL: &'static [Base] = &Base::ALL;

    fn name(self) -> &'static str {
        self.name()
    }

    fn sorts(self) -> &'static [Sort] {
        self.sorts()
    }

    fn access_columns(self) -> &'static [usize] {
        match self {
            Base::Def | Base::Refs | Base::Name => &[0, 1],
            Base::Member => &[0, 1],
            Base::Nominal | Base::Uses => &[0],
            Base::Annotation => &[0, 2],
            Base::Fact => &[2],
        }
    }

    /// Every definition of a kind and every member of a collection (a
    /// library's proofs, a big method table) can be a large share of the
    /// relation; other id- and path-keyed lookups are narrow. Without
    /// statistics this is a static guess (SPEC-007 §6.1); cost-based
    /// planning replaces it.
    fn wide(self, col: usize) -> bool {
        matches!((self, col), (Base::Def, 1) | (Base::Member, 0))
    }

    fn prefix_column(self) -> Option<usize> {
        matches!(self, Base::Name).then_some(0)
    }
}
