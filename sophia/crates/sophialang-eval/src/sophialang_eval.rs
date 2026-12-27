//! Runs closed sophialang terms: functions, `data`, `match`, recursion,
//! constants and the built-in operators, without dispatch, effects or types
//! (B-127). See `sophialang_eval.md`.

mod code;
mod machine;
mod ops;

use sophia_hash::Digest;

pub use machine::{Limits, Outcome, Run, Value, eval, run_test};
pub use sophialang_core::{Definitions, Records};

/// The interpreter's version, part of the key of a stored test result. Raise
/// it with every change after which a program may give another result, or
/// take another number of steps.
pub const VERSION: &str = "1";

/// Why a term has no value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    #[error("it ran for more than {0} steps")]
    Steps(u64),
    #[error("more than {0} calls were waiting for a result")]
    Depth(usize),
    #[error("it made more than {0} values")]
    Memory(usize),
    #[error("it reached a hole")]
    Hole,
    #[error("`{0}` is not defined")]
    Unresolved(String),
    #[error("the definition {} is not in the store", .0.short(12))]
    Missing(Digest),
    #[error("a {0} has no value")]
    NoValue(&'static str),
    #[error("the constant {} needs its own value", .0.short(12))]
    SelfReference(Digest),
    #[error("{0} cannot be run yet")]
    NotYet(String),
    #[error("{0} is called like a function")]
    NotAFunction(String),
    #[error("a `match` on {0}")]
    NotMatchable(String),
    #[error("a `match` on another type than the value's")]
    OtherType,
    #[error("no case for `{0}`")]
    NoCase(String),
    #[error("the case for `{constructor}` names {found} fields, and it has {expected}")]
    Fields {
        constructor: String,
        expected: usize,
        found: usize,
    },
    #[error("`{op}` does not take {operands}")]
    Operands { op: &'static str, operands: String },
    #[error("an erased value is used")]
    Erased,
    #[error("a test gives {0} instead of a `Bool`")]
    NotABool(String),
    #[error("the term is malformed: {0}")]
    Malformed(&'static str),
}

impl EvalError {
    /// Whether the definition's id settles it. Not when a definition is
    /// missing, or when the interpreter lacks something.
    pub fn is_settled(&self) -> bool {
        !matches!(self, EvalError::Missing(_) | EvalError::NotYet(_))
    }
}

/// [`EvalError`], and the definition whose code was running.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}")]
pub struct Failure {
    pub error: EvalError,
    pub at: Option<Digest>,
}
