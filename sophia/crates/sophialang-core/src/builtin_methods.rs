//! Methods of built-in operators and functions (B-123). See
//! `builtin_methods.md`.

use sophia_hash::{Digest, NominalId};

use crate::methods::{MethodType, Ty};
use crate::samples::builtin;
use crate::well_formed::is_builtin_type;

/// The operators that may have methods. `==` and `!=` may not yet: they
/// compare values by structure, also inside other values.
pub const OPERATORS: [&str; 8] = ["+", "-", "*", "/", "<", "<=", ">", ">="];

/// The other built-in functions that may have methods.
pub const FUNCTIONS: [&str; 3] = ["getindex", "length", "map"];

/// The name of the built-in operator or function `id`, if it may have methods.
pub fn extensible(id: &NominalId) -> Option<&'static str> {
    OPERATORS
        .into_iter()
        .chain(FUNCTIONS)
        .find(|n| builtin(n) == *id)
}

/// The type of the tree that a method belongs with: the first parameter whose
/// outermost type, after shorthands, is a `data` or a struct that is not built
/// in. A built-in has no text of its own, so its method is printed with this
/// type.
pub fn home_type(method: &MethodType) -> Option<Digest> {
    let Ty::Tuple(params) = &method.ty else {
        return None;
    };
    params.iter().find_map(|p| match p {
        Ty::Named { name, .. } | Ty::Applied { name, .. } => {
            let id: Digest = name.parse().ok()?;
            (!is_builtin_type(&id)).then_some(id)
        }
        _ => None,
    })
}

/// Why `method` cannot be a method of the built-in `id`.
pub fn refusal(id: &NominalId, method: &MethodType) -> Option<String> {
    let name = extensible(id)?;
    let takes = match &method.ty {
        Ty::Tuple(p) => p.len(),
        _ => 0,
    };
    if OPERATORS.contains(&name) && takes != 2 {
        return Some(format!(
            "a method of the operator `{name}` takes two parameters"
        ));
    }
    home_type(method).is_none().then(|| {
        format!(
            "`{name}` is built in: a method of it needs a parameter whose type is a `data` or a struct"
        )
    })
}
