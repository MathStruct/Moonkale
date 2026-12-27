//! The printer checks itself (B-110): a printed text is parsed, elaborated
//! and hashed again before it goes out. What reads back as something else is
//! shown as its core form in comments, with the reason. See `read_back.md`.

use sophia_hash::Digest;
use sophialang_core::{Definition, Kind, NominalKind, NormaliseError, Term, normalise_batch};

use crate::diagnostic::Diagnostic;
use crate::elab::{elaborate, resolve_path};
use crate::lexer::Limits;
use crate::print::{ToPrint, print};
use crate::profile::Profile;
use crate::resolve::{Based, Env};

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

fn check(env: &dyn Env, ns: &str, items: &[ToPrint], text: &str) -> Result<(), ReadBackError> {
    // No limits: they bound what a user may send, not what the store holds.
    let limits = Limits {
        max_bytes: usize::MAX,
        max_nodes: usize::MAX,
        max_definitions: usize::MAX,
    };
    let surface = crate::parser::parse(text, limits).map_err(ReadBackError::NotRead)?;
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
