//! Name resolution, shared by the parser (elaboration) and the printer, so
//! that the printer only ever emits a name that resolves back to the same
//! thing. See `resolve.md`.

use sophia_hash::{Digest, NominalId};
use sophialang_core::well_formed::ABSTRACT;
use sophialang_core::{NominalKind, Term, samples::builtin};

use crate::lexer::is_ident;

/// What a dotted path names in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Content(Digest),
    Nominal(NominalId),
}

/// The store, as the syntax layer sees it.
pub trait Env: Sync {
    /// An absolute dotted path, exactly.
    fn lookup(&self, path: &str) -> Option<Found>;
    /// The constructor names of a stored `data` definition, by index.
    fn constructors(&self, data: &Digest) -> Option<Vec<String>>;
    /// How many fields a stored `struct` has; `None` for any other nominal
    /// entity.
    fn struct_fields(&self, _: &NominalId) -> Option<usize> {
        None
    }
    /// Every name of a target, absolute.
    fn names_of(&self, target: &Digest) -> Vec<String>;
    /// What a text calls the first position: 1, as source files do
    /// (SPEC-012), unless the reader's profile says 0.
    fn index_base(&self) -> u8 {
        1
    }
}

/// The library type of positions, and the content id its definition has
/// (`sophia/lang/std/index.sph`). `@index(k)` is written and read only for
/// this id (B-042): a type of the same name with other contents is another
/// type. A test over `sophia/lang` says when the constant must change.
pub const INDEX_TYPE: &str = "std.index.Index";
pub use sophialang_core::INDEX_ID;

pub fn is_index_type(id: &Digest) -> bool {
    id.to_hex() == INDEX_ID
}

/// `env` for a reader whose first position is `base`.
pub struct Based<'a> {
    pub env: &'a dyn Env,
    pub base: u8,
}

impl Env for Based<'_> {
    fn lookup(&self, path: &str) -> Option<Found> {
        self.env.lookup(path)
    }
    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        self.env.constructors(data)
    }
    fn struct_fields(&self, id: &NominalId) -> Option<usize> {
        self.env.struct_fields(id)
    }
    fn names_of(&self, target: &Digest) -> Vec<String> {
        self.env.names_of(target)
    }
    fn index_base(&self) -> u8 {
        self.base
    }
}

/// An environment with nothing in it.
pub struct EmptyEnv;

impl Env for EmptyEnv {
    fn lookup(&self, _: &str) -> Option<Found> {
        None
    }
    fn constructors(&self, _: &Digest) -> Option<Vec<String>> {
        None
    }
    fn names_of(&self, _: &Digest) -> Vec<String> {
        Vec::new()
    }
}

/// Built-in nominal entities with intrinsic names (types and operators).
pub const BUILTINS: [&str; 31] = [
    "Int64",
    "UInt64",
    "Float64",
    "Bool",
    "Char",
    "String",
    "Ptr",
    "Any",
    "Nothing",
    "Vector",
    "Matrix",
    "Number",
    "Real",
    "Integer",
    "AbstractFloat",
    "+",
    "-",
    "*",
    "/",
    "==",
    "!=",
    "<",
    "<=",
    ">",
    ">=",
    "getindex",
    "length",
    "map",
    "reshape",
    "size",
    "vect",
];

/// The kind of nominal entity that a built-in is.
pub fn builtin_kind(name: &str) -> NominalKind {
    if ABSTRACT.contains(&name) {
        NominalKind::Abstract
    } else if name.starts_with(char::is_uppercase) {
        NominalKind::Primitive
    } else {
        NominalKind::Generic
    }
}

/// Infix operators and their precedence (higher binds tighter).
pub fn infix_prec(op: &str) -> Option<u8> {
    Some(match op {
        "==" | "!=" | "<" | "<=" | ">" | ">=" => 1,
        "+" | "-" => 2,
        "*" | "/" => 3,
        _ => return None,
    })
}

pub fn builtin_named(name: &str) -> Option<NominalId> {
    let bare = name.trim_matches('`');
    BUILTINS.contains(&bare).then(|| builtin(bare))
}

pub fn builtin_name(id: &NominalId) -> Option<&'static str> {
    BUILTINS.iter().copied().find(|n| builtin(n) == *id)
}

/// The constructors a `match` on the built-in `Bool` names, by number. The
/// numbers are hashed, so they never change (B-125).
pub const BOOL_CASES: [&str; 2] = ["false", "true"];

/// Whether a matched type is the built-in `Bool`. Its values are the literals
/// `true` and `false`, never `Con`, so only a `match` has these names.
pub fn is_bool(ty: &Term) -> bool {
    matches!(ty, Term::Nominal(id) if *id == builtin("Bool"))
}

/// The candidate absolute paths for `path` written inside namespace `ns`:
/// innermost namespace first, then outwards, then the path as written.
pub fn candidates(ns: &str, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut prefix = ns.to_string();
    while !prefix.is_empty() {
        out.push(format!("{prefix}.{path}"));
        prefix = match prefix.rfind('.') {
            Some(i) => prefix[..i].to_string(),
            None => String::new(),
        };
    }
    out.push(path.to_string());
    out
}

/// Resolves a path in a namespace, through the store then the built-ins.
pub fn resolve_global(env: &dyn Env, ns: &str, path: &str) -> Option<Found> {
    candidates(ns, path)
        .iter()
        .find_map(|c| env.lookup(c))
        .or_else(|| builtin_named(path).map(Found::Nominal))
}

/// Shortest ways to write `abs` from inside `ns`: the suffixes of the path,
/// shortest first, ending with the absolute path.
pub fn spellings(abs: &str) -> Vec<String> {
    let segs = crate::split_path(abs);
    (0..segs.len()).rev().map(|i| segs[i..].join(".")).collect()
}

/// How a name segment, as the store keeps it, is written in a text: itself,
/// or in backquotes when it is a keyword. `None` when no path spells it
/// ([`segment`] reads every spelling back to the same segment).
pub fn spell_segment(seg: &str) -> Option<String> {
    if is_ident(seg) {
        return Some(if KEYWORDS.contains(&seg) {
            format!("`{seg}`")
        } else {
            seg.into()
        });
    }
    let op = seg.strip_prefix('`')?.strip_suffix('`')?;
    let ok = !op.is_empty()
        && !is_ident(op)
        && !op
            .chars()
            .any(|c| c == '`' || c.is_whitespace() || c.is_control());
    ok.then(|| seg.into())
}

/// The segment a backquoted name denotes: backquotes around an identifier
/// only protect it from being read as a keyword (`` `let` `` is `let`);
/// around anything else they are part of the name (`` `+` ``).
pub fn segment(quoted: &str) -> String {
    if is_ident(quoted) {
        quoted.into()
    } else {
        format!("`{quoted}`")
    }
}

/// [`spell_segment`] for a whole dotted path.
pub fn spell_path(path: &str) -> Option<String> {
    let segs: Option<Vec<String>> = crate::split_path(path)
        .into_iter()
        .map(spell_segment)
        .collect();
    Some(segs?.join("."))
}

pub const KEYWORDS: [&str; 20] = [
    "function",
    "fn",
    "def",
    "end",
    "const",
    "data",
    "layout",
    "relation",
    "rule",
    "test",
    "postulate",
    "let",
    "in",
    "match",
    "true",
    "false",
    "Type",
    "Prop",
    "NaN",
    "Inf",
];
