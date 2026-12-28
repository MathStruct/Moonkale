//! Methods of built-in operators and functions (B-123). See
//! `builtin_methods.md`.

use sophia_hash::{Digest, NominalId};

use crate::INDEX_ID;
use crate::methods::{MethodType, Ty};
use crate::samples::builtin;
use crate::well_formed::is_builtin_type;

/// The operators that may have methods. `==` and `!=` may not yet: they
/// compare values by structure, also inside other values.
pub const OPERATORS: [&str; 8] = ["+", "-", "*", "/", "<", "<=", ">", ">="];

/// The other built-in functions that may have methods.
pub const FUNCTIONS: [&str; 5] = ["getindex", "length", "map", "reshape", "size"];

/// The name of the built-in operator or function `id`, if it may have methods.
pub fn extensible(id: &NominalId) -> Option<&'static str> {
    OPERATORS
        .into_iter()
        .chain(FUNCTIONS)
        .find(|n| builtin(n) == *id)
}

/// The parameters' types of a signature, and the bounds of its type
/// parameters ([`Ty::Where`]).
fn parts(signature: &Ty) -> (&[Ty], &[(u32, Ty)]) {
    match signature {
        Ty::Tuple(params) => (params, &[]),
        Ty::Where { bounds, of } => (parts(of).0, bounds),
        _ => (&[], &[]),
    }
}

/// The type of the tree that a method belongs with: the first parameter whose
/// outermost type, after shorthands, is a `data`, a struct or an abstract type
/// that is not built in. For a type parameter, that is the type of its bound,
/// also where the type itself is the argument. A built-in has no
/// text of its own, so its method is printed with this type.
pub fn home_type(method: &MethodType) -> Option<Digest> {
    let (params, bounds) = parts(&method.ty);
    let of_tree = |t: &Ty| match t {
        Ty::Named { name, .. } | Ty::Applied { name, .. } => {
            let id: Digest = name.parse().ok()?;
            (!is_builtin_type(&id)).then_some(id)
        }
        _ => None,
    };
    params
        .iter()
        .find_map(|p| match p.type_of_type().unwrap_or(p) {
            Ty::Param(k) | Ty::Within(k) => {
                let bound = bounds.iter().find(|b| b.0 == *k)?;
                of_tree(&bound.1)
            }
            t => of_tree(t),
        })
}

/// Why `method` cannot be a method of the built-in `id`.
pub fn refusal(id: &NominalId, method: &MethodType) -> Option<String> {
    let name = extensible(id)?;
    let takes = parts(&method.ty).0.len();
    if OPERATORS.contains(&name) && takes != 2 {
        return Some(format!(
            "a method of the operator `{name}` takes two parameters"
        ));
    }
    if home_type(method).is_none() {
        return Some(format!(
            "`{name}` is built in: a method of it needs a parameter whose type is a `data`, a struct or an abstract type of the program"
        ));
    }
    (name == "getindex" && built_in_wins(method)).then(|| {
        "`getindex` already means this, so the method would never be reached: \
         `T[…]` with a type first makes a vector, `v[i]` reads a `Vector` at an `Index`, \
         and `m[i, j]` a `Matrix` at two"
            .into()
    })
}

/// Whether the built-in `getindex` takes every call that this method would
/// (Array Values): a type first, a vector and an index, or a matrix and two. An
/// integer in the place of an index is the built-in's too, which refuses it.
/// `length`, `size` and `reshape` need no such case: what the built-in takes
/// has no type of the tree.
fn built_in_wins(method: &MethodType) -> bool {
    let (params, bounds) = parts(&method.ty);
    let within = |t: &'_ Ty| match t {
        Ty::Param(k) | Ty::Within(k) => bounds.iter().find(|b| b.0 == *k).map(|b| b.1.clone()),
        t => Some(t.clone()),
    };
    let params: Vec<Option<Ty>> = params.iter().map(within).collect();
    let is_type = |t: &Ty| *t == Ty::types() || t.type_of_type().is_some();
    if matches!(params.first(), Some(Some(t)) if is_type(t)) {
        return true;
    }
    let of = |t: &Ty, built_in: &str| {
        let id = builtin(built_in).to_hex();
        matches!(t, Ty::Named { name, .. } | Ty::Applied { name, .. } if *name == id)
    };
    let index = INDEX_ID.parse().ok();
    let position = |t: &Ty| {
        of(t, "Int64") || of(t, "UInt64") || index.is_some_and(|id| *t == Ty::values_of(&id))
    };
    match &params[..] {
        [Some(v), Some(i)] => of(v, "Vector") && position(i),
        [Some(m), Some(i), Some(j)] => of(m, "Matrix") && position(i) && position(j),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load::Records;
    use crate::methods::method_type;
    use crate::{Binder, Definition, Term, Usage};

    fn bounded(bounds: Vec<(u32, Ty)>, params: Vec<Ty>) -> MethodType {
        MethodType {
            ty: Ty::Where {
                bounds,
                of: Box::new(Ty::Tuple(params)),
            },
            unseen: None,
        }
    }

    /// A signature with bounds has its parameters inside `of`.
    #[test]
    fn a_signature_with_bounds_is_looked_into() {
        let tree = Digest::of(b"a tree type");
        let real = Ty::values_of(&builtin("Real"));
        let (plus, length) = (builtin("+"), builtin("length"));
        let m = bounded(
            vec![(0, real.clone())],
            vec![Ty::values_of(&tree), Ty::Param(0)],
        );
        assert_eq!(home_type(&m), Some(tree));
        assert_eq!(refusal(&plus, &m), None);
        // Built-in types alone, abstract ones included.
        let m = bounded(vec![(0, real.clone())], vec![Ty::Param(0), Ty::Param(0)]);
        assert_eq!(home_type(&m), None);
        assert!(refusal(&plus, &m).unwrap().contains("is built in"));
        assert!(refusal(&length, &m).unwrap().contains("is built in"));
        // A bound of the tree says what the parameter's type is.
        let m = bounded(vec![(0, Ty::values_of(&tree))], vec![Ty::Param(0)]);
        assert_eq!(home_type(&m), Some(tree));
        assert!(refusal(&plus, &m).unwrap().contains("takes two"));
    }

    /// `method +(a::Real, b::Real)`: the abstract numbers are built in. No
    /// text names them yet, so the definition is written by hand.
    #[test]
    fn an_abstract_built_in_is_no_type_of_the_tree() {
        let real = Box::new(Term::Nominal(builtin("Real")));
        let binder = |name: &str| Binder {
            name: name.into(),
            usage: Usage::Many,
            implicit: false,
        };
        let pi = |codomain: Term| Term::Pi {
            binder: binder("a"),
            domain: real.clone(),
            codomain: Box::new(codomain),
        };
        let lambda = |body: Term| Term::Lam {
            binder: binder("a"),
            domain: None,
            body: Box::new(body),
        };
        let def = Definition::method(
            pi(pi(Term::Nominal(builtin("Int64")))),
            lambda(lambda(Term::Var(0))),
        );
        let m = method_type(&Records::default(), &def, &[]);
        assert_eq!(m.unseen, None);
        assert_eq!(parts(&m.ty).0.len(), 2);
        assert!(refusal(&builtin("+"), &m).unwrap().contains("is built in"));
    }
}
