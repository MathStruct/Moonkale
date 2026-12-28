//! The simple type checker: whether calls, cases and results of a hashed
//! definition fit. It changes no id and claims no proof (B-130). See
//! `sophialang_check.md`.

mod check;
mod code;
mod types;

use std::collections::HashMap;

use sophia_hash::Digest;
use sophialang_core::{Definitions, Place, Term};

/// The most problems reported for one definition, of each sort.
pub const MAX_PROBLEMS: usize = 20;
/// The default bound on the work for one definition.
pub const STEPS: u64 = 1_000_000;

/// What is not right, or not known, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub place: Place,
}

/// The answer for a definition: typed when both lists are empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// What does not fit.
    pub wrong: Vec<Problem>,
    /// What this checker does not decide.
    pub undecided: Vec<Problem>,
    /// The definitions whose body this answer depends on, by id: a type was
    /// computed through them. Of all others only the interface counts.
    pub unfolded: Vec<Digest>,
    /// The nominal entities whose members it depends on: structs and abstract
    /// types whose parents were asked for, and generic functions whose
    /// methods were.
    pub nominals: Vec<Digest>,
}

impl Verdict {
    pub fn is_typed(&self) -> bool {
        self.wrong.is_empty() && self.undecided.is_empty()
    }
}

/// What a check needs besides the definition.
pub struct Checker<'d> {
    pub defs: &'d dyn Definitions,
    /// The types of the primitives.
    pub prims: &'d HashMap<String, Term>,
    /// Names a definition or a nominal entity in a message.
    pub names: &'d dyn Fn(&Digest) -> String,
    pub steps: u64,
}

impl Checker<'_> {
    /// Checks a definition that is well-formed (`sophialang_core::Checker`).
    /// Of one that is not, the broken parts are undecided.
    pub fn check(&self, id: &Digest) -> Verdict {
        check::check(self, id)
    }
}
