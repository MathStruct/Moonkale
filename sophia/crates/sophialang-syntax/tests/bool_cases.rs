//! `match` on the built-in `Bool` (B-125).

use sophialang_core::{Body, Term, normalise_one, samples};
use sophialang_syntax::{EmptyEnv, Limits, Profile, ToPrint, parse_text, print_checked};

const NOT: &str = "function not(a::Bool)::Bool
    match a :: Bool
        true => false
        false => true
    end
end
";

/// The constructor numbers are part of every such definition's id: this id
/// changes only with a new normaliser version.
#[test]
fn the_numbers_of_false_and_true_are_fixed() {
    let (items, warnings) = parse_text(&EmptyEnv, "", NOT, Limits::default()).unwrap();
    assert_eq!(warnings, []);
    let def = items[0].definition();
    let Body::Term(Term::Lam { body, .. }) = &def.body else {
        panic!("{def:?}");
    };
    let Term::Match { data, cases, .. } = &**body else {
        panic!("{def:?}");
    };
    assert_eq!(
        data.as_deref(),
        Some(&Term::Nominal(samples::builtin("Bool")))
    );
    let numbers: Vec<u32> = cases.iter().map(|c| c.constructor).collect();
    assert_eq!(numbers, [1, 0], "`true` is 1 and `false` is 0");
    let record = normalise_one(def).unwrap();
    assert_eq!(
        record.id.to_hex(),
        "424238a1e714a518f9e550ecedb86dbb26ebdaf7fc8d56928fc5c1bdd38bc1f0"
    );

    for (profile, case) in [("julia", "true => false"), ("rust", "true => false")] {
        let profile = Profile::built_in(profile).unwrap();
        let item = ToPrint {
            name: "not",
            def,
            id: Some(record.id),
            index: 0,
            relation: false,
        };
        let c = print_checked(&EmptyEnv, "", &profile, &[item]);
        assert_eq!(c.mismatch, None, "{}", c.text);
        assert!(c.text.contains(case), "{}", c.text);
    }
}

/// A value has one form: the literal. No other name is a case.
#[test]
fn a_bool_has_no_constructor_terms() {
    let t = |text: &str| parse_text(&EmptyEnv, "", text, Limits::default());
    assert!(
        t("function f(a::Bool)::Bool\n    match a :: Bool\n        yes => a\n    end\nend\n")
            .is_err()
    );
    let (items, warnings) = t("const x::Bool = Bool.`true`\n").unwrap();
    assert_eq!(warnings.len(), 1, "unresolved: {items:?}");
}
