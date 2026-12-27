//! `@index(k)` (B-042): a position of the pinned library type, counted as
//! the reader counts.

use proptest::prelude::*;
use sophia_hash::Digest;
use sophialang_core::samples::builtin;
use sophialang_core::{Definition, Lit, Term, normalise_one};
use sophialang_syntax::{
    Based, Env, Found, INDEX_ID, INDEX_TYPE, Limits, Profile, ToPrint, parse_text, print_checked,
};

/// A store that has `std.index.Index`, or something else under that name.
struct Store(Option<Digest>);

fn pinned() -> Digest {
    INDEX_ID.parse().unwrap()
}

impl Env for Store {
    fn lookup(&self, path: &str) -> Option<Found> {
        (path == INDEX_TYPE).then_some(self.0?).map(Found::Content)
    }
    fn constructors(&self, d: &Digest) -> Option<Vec<String>> {
        (Some(*d) == self.0).then(|| vec!["offset".into()])
    }
    fn names_of(&self, d: &Digest) -> Vec<String> {
        if Some(*d) == self.0 {
            vec![INDEX_TYPE.into()]
        } else {
            Vec::new()
        }
    }
}

fn position(offset: i64) -> Definition {
    let ty = Term::Ref(pinned());
    let value = Term::App(
        Box::new(Term::Con {
            ty: Box::new(ty.clone()),
            index: 0,
        }),
        vec![Term::Lit(Lit::Int64(offset))],
    );
    Definition::constant(ty, value)
}

fn printed(def: &Definition, profile: &str) -> String {
    let record = normalise_one(def).unwrap();
    let item = ToPrint {
        name: "p",
        def,
        id: Some(record.id),
        index: 0,
        nominal: false,
    };
    let profile = Profile::built_in(profile).unwrap();
    let out = print_checked(&Store(Some(pinned())), "x", &profile, &[item]);
    assert!(out.mismatch.is_none(), "{:?}: {}", out.mismatch, out.text);
    out.text
}

fn read(text: &str, base: u8, store: &Store) -> Result<Definition, String> {
    let env = Based { env: store, base };
    parse_text(&env, "x", text, Limits::default())
        .map(|(items, _)| items[0].definition().clone())
        .map_err(|d| d[0].message.clone())
}

#[test]
fn each_profile_counts_its_own_way() {
    let third = position(2);
    let julia = printed(&third, "julia");
    let rust = printed(&third, "rust");
    assert!(julia.contains("@index(3)"), "{julia}");
    assert!(rust.contains("@index(2)"), "{rust}");
    assert!(!printed(&third, "core").contains("@index"));
    // The same definition, so the same id.
    let store = Store(Some(pinned()));
    assert_eq!(read(&julia, 1, &store).unwrap(), third);
    assert_eq!(read(&rust, 0, &store).unwrap(), third);
}

#[test]
fn what_would_not_read_back_is_printed_in_full() {
    for (offset, julia, rust) in [
        (-1, false, false),
        (i64::MIN, false, false),
        (i64::MAX - 1, true, true),
        (i64::MAX, false, true),
    ] {
        let def = position(offset);
        assert_eq!(printed(&def, "julia").contains("@index"), julia, "{offset}");
        assert_eq!(printed(&def, "rust").contains("@index"), rust, "{offset}");
    }
}

#[test]
fn a_text_that_means_no_position_says_why() {
    let text = |k: u64| format!("const p::Int64 = @index({k})");
    let store = Store(Some(pinned()));
    let e = read(&text(0), 1, &store).unwrap_err();
    assert!(e.contains("count from 1"), "{e}");
    assert!(read(&text(0), 0, &store).is_ok());
    let e = read(&text(1 << 63), 0, &store).unwrap_err();
    assert!(e.contains("is no position"), "{e}");
    let e = read(&text(1), 1, &Store(None)).unwrap_err();
    assert!(e.contains("does not have"), "{e}");
    let e = read(&text(1), 1, &Store(Some(builtin("Int64")))).unwrap_err();
    assert!(e.contains("another"), "{e}");
}

proptest! {
    #[test]
    fn any_offset_round_trips(offset in prop_oneof![any::<i64>(), -3i64..300, i64::MAX - 3..=i64::MAX]) {
        let def = position(offset);
        for profile in ["julia", "rust"] {
            printed(&def, profile);
        }
        prop_assert!(!printed(&def, "core").contains("@index"));
    }
}
