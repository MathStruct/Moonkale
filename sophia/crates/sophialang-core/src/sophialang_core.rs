//! sophialang's core: terms, definitions, the canonical encoding and the
//! normaliser that turns definitions into content-addressed records for the
//! Sophia store. See `sophialang_core.md` and SPEC-003.

pub mod builtin_methods;
pub mod debug;
pub mod definition;
pub mod encode;
pub mod load;
pub mod methods;
pub mod named;
pub mod normalise;
pub mod prims;
pub mod samples;
pub mod signatures;
pub mod term;
pub mod well_formed;

pub use definition::{Body, Constructor, Definition, Field, Kind, NominalKind, Place};
pub use load::{Definitions, Records, load_record};
pub use named::named_nominal;
pub use normalise::{LANG, NORMALISER, NormaliseError, normalise_batch, normalise_one};
pub use term::{Aspect, Binder, Case, Lit, Term, Usage};
pub use well_formed::{Checker, Fault, Located};

use sophia_hash::Record;

/// Decodes a stored record back into a definition, with its display names.
pub fn definition_of(record: &Record) -> Result<Definition, encode::DecodeError> {
    let mut d = encode::decode(&record.bytes)?;
    encode::apply_display(&mut d, &record.display)?;
    Ok(d)
}
