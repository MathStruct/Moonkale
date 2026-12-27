//! Runs closed sophialang terms: functions, `data`, `match`, recursion,
//! constants and the built-in operators, without dispatch, effects or types
//! (B-127). See `sophialang_eval.md`.

mod code;
mod machine;
mod ops;

use std::collections::HashMap;

use sophia_hash::{Digest, Record};
use sophialang_core::{Definition, definition_of};

pub use machine::{Limits, Outcome, Run, Value, eval, run_test};

/// Where definitions come from.
pub trait Definitions {
    /// The definition, and the ids of its recursive group's members in their
    /// canonical order (only itself when it is not recursive with others).
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)>;
}

/// Definitions held in memory.
#[derive(Debug, Default)]
pub struct Records {
    by_id: HashMap<Digest, Record>,
    groups: HashMap<Digest, Vec<(u32, Digest)>>,
}

impl Records {
    pub fn new<'a>(records: impl IntoIterator<Item = &'a Record>) -> Records {
        let mut out = Records::default();
        for r in records {
            if out.by_id.insert(r.id, r.clone()).is_none() {
                let g = out.groups.entry(r.component).or_default();
                g.push((r.index, r.id));
            }
        }
        for g in out.groups.values_mut() {
            g.sort();
        }
        out
    }
}

impl Definitions for Records {
    fn load(&self, id: &Digest) -> Option<(Definition, Vec<Digest>)> {
        let r = self.by_id.get(id)?;
        let group = self.groups.get(&r.component)?;
        let whole = group.len() == r.component_size as usize
            && group.iter().enumerate().all(|(i, m)| m.0 as usize == i);
        if !whole {
            return None;
        }
        Some((definition_of(r).ok()?, group.iter().map(|m| m.1).collect()))
    }
}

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

/// [`EvalError`], and the definition whose code was running.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{error}")]
pub struct Failure {
    pub error: EvalError,
    pub at: Option<Digest>,
}
