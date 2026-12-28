//! Runs closed sophialang terms: functions, `data`, structs, `match`,
//! recursion, constants, the built-in operators, primitives and generic
//! functions, without effects or type checks (B-127, B-131). See
//! `sophialang_eval.md`.

mod code;
mod dispatch;
mod machine;
mod ops;
mod types;

use sophia_hash::Digest;

pub use dispatch::{Dispatched, NoMethods, Trace, World};
pub use machine::{Limits, Outcome, Run, Value, eval, eval_in, run_test, test_in};
pub use sophialang_core::{Definitions, Records};

/// The interpreter's version, part of the key of a stored test result. Raise
/// it with every change after which a program may give another result, or
/// take another number of steps. A primitive's meaning is part of that
/// (`tests/prims.rs` fails when the table changes and this does not).
pub const VERSION: &str = "12";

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
    #[error("`{0}` is not defined in this world, or has no methods")]
    NoGeneric(String),
    /// The world is older than the last collection of a store built from
    /// files (SR-146).
    #[error("a method of `{generic}` in this world is no longer in the store ({})", .method.short(12))]
    Gone { generic: String, method: Digest },
    /// `call` is the generic function and the arguments, as text.
    #[error("no method for {call}")]
    NoMethod { call: String },
    #[error("{methods} methods for {call}, and none is more specific than the others")]
    Ambiguous { call: String, methods: usize },
    /// Which method a call takes would rest on what a run cannot see.
    #[error("{call} may need the method {}, whose signature names {why}", .method.short(12))]
    Unseen {
        call: String,
        method: Digest,
        why: &'static str,
    },
    #[error("an erased value is used")]
    Erased,
    /// Julia's `BoundsError`; the position counted from 1.
    #[error("`@index({position})` of a vector of {length} elements")]
    Bounds { position: i64, length: u32 },
    /// Both positions counted from 1.
    #[error("`@index({row}), @index({column})` of a matrix of {rows} rows and {columns} columns")]
    MatrixBounds {
        row: i64,
        column: i64,
        rows: i64,
        columns: i64,
    },
    /// Julia's `DimensionMismatch`, and its `ArgumentError` for a size that
    /// is negative or too large.
    #[error("{length} elements make no matrix of {rows} rows and {columns} columns")]
    Shape {
        length: u32,
        rows: i64,
        columns: i64,
    },
    #[error("a matrix has no dimension {0}: the first is 1")]
    Dimension(i64),
    #[error("an array is indexed by an `Index`, not by `{0}`: the first position is `@index(1)`")]
    NotAnIndex(String),
    #[error("a vector of {0}, which are of two types: write `Any[…]`, or the type before `[`")]
    MixedElements(String),
    #[error("a run does not see the whole type of {0}: write `Any[…]`, or the type before `[`")]
    UnknownElement(String),
    #[error("the element type of `T[…]` is erased, or a function type")]
    ElementTypeUnknown,
    #[error("{value} is no {of}")]
    NotAnElement { value: String, of: String },
    /// Julia's `TypeError` for a type parameter.
    #[error("{given} is not within {bound}, which `{of}` asks of its type parameter")]
    OutOfBound {
        given: String,
        bound: String,
        of: String,
    },
    #[error("a test gives {0} instead of a `Bool`")]
    NotABool(String),
    #[error("the term is malformed: {0}")]
    Malformed(&'static str),
}

impl EvalError {
    /// Whether the definition's id settles it. Not when a definition is
    /// missing, when the interpreter lacks something, or when another world
    /// may give something else: a [`Trace`] says what a run read of it.
    pub fn is_settled(&self) -> bool {
        !matches!(
            self,
            EvalError::Missing(_)
                | EvalError::NotYet(_)
                | EvalError::NoGeneric(_)
                | EvalError::Gone { .. }
                | EvalError::NoMethod { .. }
                | EvalError::Ambiguous { .. }
                | EvalError::Unseen { .. }
        )
    }
}

/// [`EvalError`], and the definition whose code was running.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}")]
pub struct Failure {
    pub error: EvalError,
    pub at: Option<Digest>,
}
