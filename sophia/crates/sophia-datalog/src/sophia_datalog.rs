//! Stratified Datalog with negation, comparisons and a grouped `count`, over
//! facts the caller provides (ADR-0038): the query IR, its Julia-flavoured
//! syntax, static checks, the planner, the magic-set rewrite and a native
//! executor with limits. `sophia-query` runs it over a Sophia store. See
//! `sophia_datalog.md`.

pub mod check;
pub mod eval;
pub mod ir;
pub mod magic;
pub mod plan;
mod schema;
pub mod syntax;
#[cfg(test)]
mod test_schema;

pub use schema::{Relations, Schema};

/// Why a query was refused or a run stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("{message} (at byte {at})")]
    Parse { at: usize, message: String },
    #[error("{0}")]
    Check(String),
    #[error("limit reached: {0}")]
    Limit(String),
}

impl Error {
    pub(crate) fn parse(at: usize, message: impl Into<String>) -> Self {
        Error::Parse {
            at,
            message: message.into(),
        }
    }
}
