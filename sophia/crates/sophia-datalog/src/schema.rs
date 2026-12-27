//! What the engine is told about the facts: which base relations there are
//! ([`Schema`]) and how to read them ([`Relations`]). See `schema.md`.

use std::fmt::Debug;
use std::hash::Hash;

use crate::Error;
use crate::ir::{Sort, Val};

/// The base relations of one schema, usually an enum with a variant for
/// each. The query IR is written over it: [`crate::ir::Pred::Base`].
pub trait Schema: Copy + Eq + Hash + Ord + Debug + 'static {
    /// Every base relation.
    const ALL: &'static [Self];

    /// The name a query calls the relation by.
    fn name(self) -> &'static str;

    /// The sort of each column.
    fn sorts(self) -> &'static [Sort];

    /// The columns [`Relations::probe`] can look up directly.
    fn access_columns(self) -> &'static [usize];

    /// Whether a lookup by this column can return a large share of the
    /// relation, a static guess for the planner.
    fn wide(self, _col: usize) -> bool {
        false
    }

    /// The text column [`Relations::prefix`] reads by, if there is one.
    fn prefix_column(self) -> Option<usize> {
        None
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|b| b.name() == name)
    }
}

/// The facts of a run. The executor memoises what it reads and charges it to
/// the run's limits, so an implementation only fetches.
pub trait Relations {
    type Schema: Schema;
    /// What a run fails with: the engine's own errors, and the source's.
    type Error: From<Error>;

    /// The tuples whose column `col` equals `key`. `col` is one of
    /// [`Schema::access_columns`].
    fn probe(
        &self,
        relation: Self::Schema,
        col: usize,
        key: &Val,
    ) -> Result<Vec<Vec<Val>>, Self::Error>;

    /// Every tuple.
    fn scan(&self, relation: Self::Schema) -> Result<Vec<Vec<Val>>, Self::Error>;

    /// The tuples whose [`Schema::prefix_column`] starts with `prefix`. Only
    /// called for a relation that names such a column.
    fn prefix(&self, relation: Self::Schema, prefix: &str) -> Result<Vec<Vec<Val>>, Self::Error>;
}
