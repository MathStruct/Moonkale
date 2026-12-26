//! Nominal ids for code whose truth is text files: the nonce is derived from
//! the full name, so every clone computes the same id (SPEC-012 §5). See
//! `named.md`.

use sophia_hash::canonical::Writer;
use sophia_hash::{Digest, NominalId, merkle::nominal_id};

use crate::normalise::LANG;

/// The id of the nominal entity of this kind with this full name, in a store
/// built from files. A store that is its own truth draws ids at random
/// (`Store::new_nominal`).
pub fn named_nominal(kind: &str, path: &str) -> NominalId {
    let mut w = Writer::with_capacity(96);
    w.str("sophialang", "named-nominal-v1");
    w.str("path", path);
    nominal_id(LANG, kind, Digest::of(&w.finish()).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_one_id_per_kind() {
        let id = named_nominal("relation", "std.order.less");
        assert_eq!(id, named_nominal("relation", "std.order.less"));
        assert_ne!(id, named_nominal("generic", "std.order.less"));
        assert_ne!(id, named_nominal("relation", "std.order.more"));
        // Written into stores and, from the freeze on, into a file: fixed.
        assert_eq!(
            id.to_hex(),
            "c8795d4440d9484efba06d8f3c23fbcae865310c3848ba914370cf195908ef28"
        );
    }
}
