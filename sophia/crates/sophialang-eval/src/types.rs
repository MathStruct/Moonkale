//! Types while a program runs: what a constructor that keeps its type
//! arguments is given, and what dispatch asks for. See `sophialang_eval.md`.

use std::collections::HashMap;
use std::sync::LazyLock;

use sophia_hash::Digest;
use sophialang_core::methods::Ty;
use sophialang_core::samples::builtin;

/// An index into [`Types`]. Equal types have equal ones.
pub(crate) type TypeId = u32;

/// A type that is not known: an erased one, a function type.
pub(crate) const UNKNOWN: TypeId = 0;
/// The type of types.
pub(crate) const TYPE: TypeId = 1;
/// The type of every function.
pub(crate) const FUNCTION: TypeId = 2;

/// The largest type that dispatch looks at, in names, and the deepest. One
/// that is larger is not known from there on.
const LARGEST: usize = 1000;
const DEEPEST: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Applied {
    name: Digest,
    args: Vec<TypeId>,
}

/// What a constructor makes, from its fields.
#[derive(Debug, Clone)]
pub(crate) enum Made {
    Field(usize),
    Is(TypeId),
    Applied(Digest, Vec<Made>),
}

/// Every type that a run has met, once.
#[derive(Debug, Default)]
pub(crate) struct Types {
    applied: Vec<Applied>,
    /// For each of them, whether nothing in it is `UNKNOWN`.
    known: Vec<bool>,
    ids: HashMap<Applied, TypeId>,
    /// Names and arguments held.
    pub size: usize,
}

/// Stands for "the type itself" before its one argument. No type has it.
static ITSELF: LazyLock<Digest> = LazyLock::new(|| Digest::of(b"sophialang the type itself"));

/// The first id of `Types::applied`.
const FIRST: TypeId = 3;

impl Types {
    pub fn named(&mut self, name: Digest) -> TypeId {
        self.intern(name, Vec::new())
    }

    fn intern(&mut self, name: Digest, args: Vec<TypeId>) -> TypeId {
        let t = Applied { name, args };
        if let Some(id) = self.ids.get(&t) {
            return *id;
        }
        let id = FIRST + self.applied.len() as TypeId;
        self.size += 1 + t.args.len();
        self.known.push(t.args.iter().all(|a| self.is_known(*a)));
        self.ids.insert(t.clone(), id);
        self.applied.push(t);
        id
    }

    fn get(&self, t: TypeId) -> Option<&Applied> {
        self.applied.get(t.checked_sub(FIRST)? as usize)
    }

    /// Whether two equal ids mean equal types.
    pub fn is_known(&self, t: TypeId) -> bool {
        match t.checked_sub(FIRST) {
            Some(i) => self.known[i as usize],
            None => t == TYPE,
        }
    }

    /// `Vector(element)`, or `Matrix(element)`.
    pub fn array(&mut self, element: TypeId, matrix: bool) -> TypeId {
        let name = if matrix { "Matrix" } else { "Vector" };
        self.intern(builtin(name), vec![element])
    }

    /// Whether a value whose type is seen as `seen` may be of the type
    /// `written`: they differ nowhere that the value shows.
    pub fn agrees(&self, written: TypeId, seen: TypeId) -> bool {
        let mut work = vec![(written, seen)];
        while let Some((w, s)) = work.pop() {
            if w == s || s == UNKNOWN || self.is_any(w) {
                continue;
            }
            match (self.get(w), self.get(s)) {
                (Some(w), Some(s)) if w.name == s.name && w.args.len() == s.args.len() => {
                    work.extend(w.args.iter().copied().zip(s.args.iter().copied()));
                }
                _ => return false,
            }
        }
        true
    }

    fn is_any(&self, t: TypeId) -> bool {
        self.get(t).is_some_and(|t| t.name == builtin("Any"))
    }

    /// `t` with one more argument.
    pub fn apply(&mut self, t: TypeId, arg: TypeId) -> TypeId {
        let Some(Applied { name, args }) = self.get(t) else {
            return UNKNOWN;
        };
        let (name, mut args) = (*name, args.clone());
        args.push(arg);
        self.intern(name, args)
    }

    /// What dispatch is told of the type `t` as an argument.
    pub fn itself(&mut self, t: TypeId) -> TypeId {
        self.intern(*ITSELF, vec![t])
    }

    pub fn arguments(&self, t: TypeId) -> usize {
        self.get(t).map_or(0, |t| t.args.len())
    }

    pub fn name(&self, t: TypeId) -> Option<(Digest, &[TypeId])> {
        self.get(t).map(|t| (t.name, &t.args[..]))
    }

    /// Reads what [`sophialang_core::methods::constructed`] says.
    pub fn made(&mut self, t: &Ty) -> Made {
        match t {
            Ty::Param(k) => Made::Field(*k as usize),
            Ty::Any => Made::Is(self.named(builtin("Any"))),
            Ty::Named { name, .. } if *t != Ty::types() => match name.parse() {
                Ok(id) => Made::Is(self.named(id)),
                Err(_) => Made::Is(UNKNOWN),
            },
            Ty::Named { .. } => Made::Is(TYPE),
            Ty::Applied { name, args } => {
                let Ok(id) = name.parse() else {
                    return Made::Is(UNKNOWN);
                };
                let args: Vec<Made> = args.iter().map(|a| self.made(a)).collect();
                let fixed: Option<Vec<TypeId>> = args
                    .iter()
                    .map(|a| match a {
                        Made::Is(t) => Some(*t),
                        _ => None,
                    })
                    .collect();
                match fixed {
                    Some(args) => Made::Is(self.intern(id, args)),
                    None => Made::Applied(id, args),
                }
            }
            _ => Made::Is(UNKNOWN),
        }
    }

    /// The type of a value with these fields.
    pub fn make(&mut self, made: &Made, field: &dyn Fn(usize) -> TypeId) -> TypeId {
        match made {
            Made::Is(t) => *t,
            Made::Field(i) => field(*i),
            Made::Applied(name, args) => {
                let args = args.iter().map(|a| self.make(a, field)).collect();
                self.intern(*name, args)
            }
        }
    }

    /// The type as dispatch reads it.
    pub fn ty(&self, t: TypeId) -> Ty {
        self.unfold(t, &mut LARGEST.clone(), 0)
    }

    fn unfold(&self, t: TypeId, left: &mut usize, depth: usize) -> Ty {
        let rest = left.checked_sub(1).filter(|_| depth < DEEPEST);
        let Some(rest) = rest else {
            return Ty::Unknown;
        };
        *left = rest;
        match (t, self.get(t)) {
            (TYPE, _) => Ty::types(),
            (FUNCTION, _) => Ty::functions(),
            (_, Some(t)) if t.name == *ITSELF => {
                Ty::type_itself(self.unfold(t.args[0], left, depth + 1))
            }
            (_, Some(t)) if t.name == builtin("Any") => Ty::Any,
            (_, Some(t)) if t.args.is_empty() => Ty::values_of(&t.name),
            (_, Some(t)) => {
                let args = t.args.iter().map(|a| self.unfold(*a, left, depth + 1));
                Ty::applied(&t.name, args.collect())
            }
            _ => Ty::Unknown,
        }
    }
}
