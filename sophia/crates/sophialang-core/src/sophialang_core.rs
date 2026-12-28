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

/// The content id of `std.index.Index` (`sophia/lang/std/index.sph`), the
/// type of positions, which the program knows: `@index` writes its values and
/// `getindex` takes them. A type of the same name with other contents is
/// another type. A test over `sophia/lang` says when this must change.
pub const INDEX_ID: &str = "e2e972654369c7a11786480493231f5f873227712974fc3f6e26d8aeb3274e23";

/// Decodes a stored record back into a definition, with its display names.
pub fn definition_of(record: &Record) -> Result<Definition, encode::DecodeError> {
    let mut d = encode::decode(&record.bytes)?;
    encode::apply_display(&mut d, &record.display)?;
    Ok(d)
}
