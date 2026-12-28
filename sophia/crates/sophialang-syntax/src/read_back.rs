//! The printer checks itself (B-110): a printed text is parsed, elaborated
//! and hashed again before it goes out. What reads back as something else is
//! shown as its core form in comments, with the reason. See `read_back.md`.

use std::collections::HashMap;

use sophia_hash::{Digest, NominalId};
use sophialang_core::{Definition, Kind, NominalKind, NormaliseError, Term, normalise_batch};

use crate::diagnostic::Diagnostic;
use crate::elab::{elaborate, resolve_path};
use crate::lexer::Limits;
use crate::print::{ToPrint, print, print_method};
use crate::profile::{Blocks, Profile};
use crate::resolve::{Based, Env, spell_segment};

/// No limits: they bound what a user may send, not what the store holds.
const UNBOUNDED: Limits = Limits {
    max_bytes: usize::MAX,
    max_nodes: usize::MAX,
    max_definitions: usize::MAX,
};

/// Why a printed text does not stand for the definitions it was printed from.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ReadBackError {
    #[error("it does not parse: {}", .0.message)]
    NotRead(Diagnostic),
    #[error("reading it failed")]
    Panicked,
    #[error("it reads as {found} definitions instead of {expected}")]
    Count { expected: usize, found: usize },
    #[error("`{expected}` reads as `{found}`")]
    Name { expected: String, found: String },
    #[error("`{0}` reads as another kind of item")]
    Kind(String),
    #[error("`{0}` reads as another definition")]
    Changed(String),
    #[error("it cannot be hashed: {0}")]
    NotHashed(String),
}

impl From<NormaliseError> for ReadBackError {
    fn from(e: NormaliseError) -> Self {
        ReadBackError::NotHashed(e.to_string())
    }
}

/// A text that is safe to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    /// The printed text, or, with a `mismatch`, a commented core form that
    /// defines nothing.
    pub text: String,
    pub mismatch: Option<ReadBackError>,
}

/// [`print`], checked with [`read_back`]. `items` is what `print` takes: one
/// definition or one whole recursive group. A display-only profile's text is
/// never read, so it is not checked.
pub fn print_checked(env: &dyn Env, ns: &str, profile: &Profile, items: &[ToPrint]) -> Checked {
    let text = print(env, ns, profile, items);
    if !profile.editable {
        return Checked {
            text,
            mismatch: None,
        };
    }
    // Read as the reader reads it: `@index` counts from their base.
    let based = Based {
        env,
        base: profile.index_base,
    };
    match read_back(&based, ns, items, &text) {
        Ok(()) => Checked {
            text,
            mismatch: None,
        },
        Err(e) => Checked {
            text: core_form(items, &e),
            mismatch: Some(e),
        },
    }
}

/// Whether `text`, read in namespace `ns`, gives exactly `items`: the same
/// names, and definitions with the same ids. An unresolved name that
/// resolves by now may read as what it resolves to (SPEC-005 §5).
pub fn read_back(
    env: &dyn Env,
    ns: &str,
    items: &[ToPrint],
    text: &str,
) -> Result<(), ReadBackError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(env, ns, items, text)))
        .unwrap_or(Err(ReadBackError::Panicked))
}

/// The text of a generic function: its declaration and its methods.
#[derive(Debug, Clone)]
pub struct GenericText {
    pub checked: Checked,
    /// What the comments of each method are filed under in the text, and
    /// which of `methods` it is, in the order printed.
    pub methods: Vec<(String, usize)>,
}

/// Prints the generic function `name` (entity `id`) with its methods, in an
/// order that depends on their text alone, and reads it back as
/// [`print_checked`] does.
pub fn print_generic_checked(
    env: &dyn Env,
    ns: &str,
    profile: &Profile,
    name: &str,
    id: NominalId,
    methods: &[&Definition],
) -> GenericText {
    let semi = if profile.blocks == Blocks::Braces {
        ";"
    } else {
        ""
    };
    let mut printed: Vec<(String, String, usize)> = methods
        .iter()
        .enumerate()
        .map(|(k, def)| {
            let (written, text) = print_method(env, ns, profile, id, def);
            (text, written, k)
        })
        .collect();
    printed.sort();
    let mut text = format!(
        "generic {}{semi}\n",
        spell_segment(name).unwrap_or(name.into())
    );
    let mut labels = Vec::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    for (method, written, k) in printed {
        text.push('\n');
        text.push_str(&method);
        let n = count.entry(written.replace('`', "")).or_default();
        labels.push((format!("{written}#{n}"), k));
        *n += 1;
    }
    let mismatch = if profile.editable {
        let based = Based {
            env,
            base: profile.index_base,
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            check_generic(&based, ns, name, id, methods, &text)
        }))
        .unwrap_or(Err(ReadBackError::Panicked))
        .err()
    } else {
        None
    };
    if let Some(e) = &mismatch {
        text = format!("#! generic {name}: the text does not read back ({e})\n");
        for def in methods {
            text.push_str(&format!("#! {def:?}\n"));
        }
    }
    GenericText {
        checked: Checked { text, mismatch },
        methods: labels,
    }
}

fn check_generic(
    env: &dyn Env,
    ns: &str,
    name: &str,
    id: NominalId,
    methods: &[&Definition],
    text: &str,
) -> Result<(), ReadBackError> {
    let surface = crate::parser::parse(text, UNBOUNDED).map_err(ReadBackError::NotRead)?;
    let (parsed, _) = elaborate(env, ns, &surface).map_err(ReadBackError::NotRead)?;
    if parsed.len() != methods.len() + 1 {
        return Err(ReadBackError::Count {
            expected: methods.len() + 1,
            found: parsed.len(),
        });
    }
    // An unresolved name that resolves by now may read as what it resolves
    // to, on both sides ([`read_back`]).
    let settle = |d: &Definition| {
        d.clone().map_terms(&mut |t| match &t {
            Term::Unresolved(p) => match resolve_path(env, ns, &surface, p) {
                Some(Term::Draft(0)) => Term::Nominal(id),
                Some(now) => now,
                None => t,
            },
            _ => t,
        })
    };
    let mut got = Vec::new();
    for item in &parsed[1..] {
        if !matches!(item.method_of(), Some(Term::Draft(0))) {
            return Err(ReadBackError::Kind(name.into()));
        }
        let def = item.definition().clone().map_terms(&mut |t| match t {
            Term::Draft(0) => Term::Nominal(id),
            t => t,
        });
        got.extend(ids(&[settle(&def)])?);
    }
    let mut want = Vec::new();
    for def in methods {
        want.extend(ids(&[settle(def)])?);
    }
    got.sort();
    want.sort();
    if got != want {
        return Err(ReadBackError::Changed(name.into()));
    }
    Ok(())
}

fn check(env: &dyn Env, ns: &str, items: &[ToPrint], text: &str) -> Result<(), ReadBackError> {
    let surface = crate::parser::parse(text, UNBOUNDED).map_err(ReadBackError::NotRead)?;
    let (parsed, _) = elaborate(env, ns, &surface).map_err(ReadBackError::NotRead)?;
    if parsed.len() != items.len() {
        return Err(ReadBackError::Count {
            expected: items.len(),
            found: parsed.len(),
        });
    }
    for (want, got) in items.iter().zip(&parsed) {
        if want.name != got.name() {
            return Err(ReadBackError::Name {
                expected: want.name.into(),
                found: got.name().into(),
            });
        }
        let kind = want.nominal.then_some(match want.def.kind {
            Kind::Layout => NominalKind::Struct,
            Kind::Abstract => NominalKind::Abstract,
            _ => NominalKind::Relation,
        });
        if kind != got.nominal_kind() {
            return Err(ReadBackError::Kind(want.name.into()));
        }
    }
    let defs: Vec<Definition> = parsed.iter().map(|i| i.definition().clone()).collect();
    let ids = ids(&defs)?;
    if items.iter().zip(&ids).all(|(i, id)| i.id == Some(*id)) {
        return Ok(());
    }
    // The slow way: hash the originals too, with every unresolved name that
    // resolves by now replaced, on both sides, by what it resolves to.
    let settle = |d: &Definition| {
        d.clone().map_terms(&mut |t| {
            let now = match &t {
                Term::Unresolved(p) => resolve_path(env, ns, &surface, p),
                _ => None,
            };
            now.unwrap_or(t)
        })
    };
    let originals: Vec<Definition> = items
        .iter()
        .map(|i| {
            settle(i.def).map_terms(&mut |t| match t {
                Term::Member(k) => match items.iter().position(|g| g.index == k) {
                    Some(p) => Term::Draft(p as u32),
                    None => Term::Member(k),
                },
                t => t,
            })
        })
        .collect();
    let expected = self::ids(&originals)?;
    let found = self::ids(&defs.iter().map(settle).collect::<Vec<_>>())?;
    match expected.iter().zip(&found).position(|(a, b)| a != b) {
        None => Ok(()),
        Some(k) => Err(ReadBackError::Changed(items[k].name.into())),
    }
}

fn ids(defs: &[Definition]) -> Result<Vec<Digest>, ReadBackError> {
    let records = normalise_batch(defs, &mut Default::default())?;
    Ok(records.into_iter().map(|r| r.id).collect())
}

/// The core terms, every line a remark (`#!`), so that the text defines
/// nothing and saving it attaches nothing to what follows.
fn core_form(items: &[ToPrint], why: &ReadBackError) -> String {
    let mut body = format!(
        "Read-only: the printed text would not read back as the same definition ({why}).\nIts core form:\n"
    );
    for i in items {
        body.push_str(&format!("{} = {:#?}\n", i.name, i.def));
    }
    body.lines().map(|l| format!("#! {l}\n")).collect()
}
