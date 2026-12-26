//! Round-trip claims of the Gemini review of 2026-12-04 (G-BUG-02 to 06),
//! one test per claim, written from SPEC-005 §5 rule 2 (print, parse back:
//! same id, same text), and the cases found while fixing them (B-097, B-101).

use std::collections::HashMap;

use sophia_hash::{Digest, Record};
use sophialang_core::{
    Binder, Body, Case, Constructor, Definition, Field, Kind, Lit, Term, Usage, definition_of,
    normalise_batch, samples,
};
use sophialang_syntax::{EmptyEnv, Env, Found, Limits, Profile, ToPrint, parse_text, print};

// The store environment and round-trip check are adapted from round_trip.rs.
#[derive(Default)]
struct SampleEnv {
    names: HashMap<String, Found>,
    records: HashMap<Digest, Record>,
}

impl SampleEnv {
    fn insert(&mut self, name: &str, def: Definition) -> Term {
        let record = normalise(&def);
        let id = record.id;
        self.names.insert(name.into(), Found::Content(id));
        self.records.insert(id, record);
        Term::Ref(id)
    }
}

impl Env for SampleEnv {
    fn lookup(&self, path: &str) -> Option<Found> {
        self.names.get(path).copied()
    }

    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        let def = definition_of(self.records.get(data)?).ok()?;
        match def.body {
            Body::Constructors(cs) => Some(cs.into_iter().map(|c| c.name).collect()),
            _ => None,
        }
    }

    fn names_of(&self, target: &Digest) -> Vec<String> {
        self.names
            .iter()
            .filter(|&(_, found)| *found == Found::Content(*target))
            .map(|(name, _)| name.clone())
            .collect()
    }
}

fn normalise(def: &Definition) -> Record {
    normalise_batch(std::slice::from_ref(def), &mut Default::default())
        .unwrap()
        .remove(0)
}

/// Round-trips in both editable profiles; returns the Julia text.
fn check(env: &dyn Env, def: Definition) -> String {
    check_in(env, &Profile::built_in("rust").unwrap(), &def);
    check_in(env, &Profile::julia(), &def)
}

fn check_in(env: &dyn Env, profile: &Profile, def: &Definition) -> String {
    let original = normalise(def);
    let render = |def, record: &Record| {
        print(
            env,
            "sample",
            profile,
            &[ToPrint {
                name: "review",
                def,
                id: Some(record.id),
                index: record.index,
                relation: false,
            }],
        )
    };
    let stored = definition_of(&original).unwrap();
    let text = render(&stored, &original);
    let (items, _) = parse_text(env, "sample", &text, Limits::default())
        .unwrap_or_else(|errors| panic!("Printed text did not parse:\n{text}{errors:?}"));
    assert_eq!(items.len(), 1, "Expected one parsed definition:\n{text}");
    let parsed = items[0].definition();
    let rehashed = normalise(parsed);
    assert_eq!(
        original.id, rehashed.id,
        "Content id changed on round trip:\n{text}"
    );
    assert_eq!(
        text,
        render(parsed, &rehashed),
        "Printed text changed on round trip"
    );
    text
}

fn int64() -> Term {
    Term::Nominal(samples::builtin("Int64"))
}

#[test]
fn g_bug_02_match_arm_preserves_dependent_pi_binder() {
    check(
        &EmptyEnv,
        Definition::test(Term::Match {
            scrutinee: Box::new(Term::Lit(Lit::Int64(0))),
            data: None,
            motive: None,
            cases: vec![Case {
                constructor: 0,
                binders: vec![Binder::named("_")],
                // The codomain uses x beneath an anonymous Pi. If x prints
                // anonymously too, the reference resolves to the closer Pi.
                body: Term::pi(
                    "x",
                    Term::Type(0),
                    Term::pi("_", Term::Type(0), Term::Var(1)),
                ),
            }],
        }),
    );
}

/// Control for G-BUG-02: the same Pi outside a `Match` arm round-trips, so
/// the failure above comes from the arm.
#[test]
fn g_bug_02_control_the_same_pi_outside_a_match_round_trips() {
    check(
        &EmptyEnv,
        Definition::test(Term::pi(
            "x",
            Term::Type(0),
            Term::pi("_", Term::Type(0), Term::Var(1)),
        )),
    );
}

#[test]
fn g_bug_03_minimum_int64_round_trips() {
    check(&EmptyEnv, Definition::test(Term::Lit(Lit::Int64(i64::MIN))));
}

#[test]
fn g_bug_04_implicit_many_binder_preserves_usage() {
    check(
        &EmptyEnv,
        Definition::test(Term::Lam {
            binder: Binder {
                name: "x".into(),
                usage: Usage::Many,
                implicit: true,
            },
            domain: Some(Box::new(int64())),
            body: Box::new(Term::Var(0)),
        }),
    );
}

#[test]
fn g_bug_04_function_preserves_lambda_binder_flags() {
    let binder = Binder {
        name: "x".into(),
        usage: Usage::One,
        implicit: true,
    };
    check(
        &EmptyEnv,
        Definition::method(
            Term::Pi {
                binder: binder.clone(),
                domain: Box::new(int64()),
                codomain: Box::new(int64()),
            },
            Term::Lam {
                binder,
                domain: None,
                body: Box::new(Term::Var(0)),
            },
        ),
    );
}

#[test]
fn g_bug_05_match_preserves_motive() {
    check(
        &EmptyEnv,
        Definition::test(Term::Match {
            scrutinee: Box::new(Term::Lit(Lit::Int64(0))),
            data: None,
            motive: Some(Box::new(Term::lam("_", int64()))),
            cases: vec![Case {
                constructor: 0,
                binders: vec![],
                body: Term::Lit(Lit::Int64(1)),
            }],
        }),
    );
}

#[test]
fn g_bug_05_match_preserves_constructor_with_duplicate_name() {
    let mut env = SampleEnv::default();
    let constructors = vec![
        Constructor {
            name: "same".into(),
            ty: Term::Draft(0)
        };
        2
    ];
    let data = env.insert(
        "sample.Choice",
        Definition::data(Term::Type(0), constructors),
    );
    check(
        &env,
        Definition::test(Term::Match {
            scrutinee: Box::new(Term::Con {
                ty: Box::new(data.clone()),
                index: 1,
            }),
            data: Some(Box::new(data)),
            motive: None,
            cases: vec![Case {
                constructor: 1,
                binders: vec![],
                body: Term::Lit(Lit::Int64(0)),
            }],
        }),
    );
}

#[test]
fn g_bug_06_constructor_of_applied_type_round_trips() {
    let mut env = SampleEnv::default();
    let vec_type = env.insert(
        "sample.Vec",
        Definition::data(
            Term::pi("T", Term::Type(0), Term::Type(0)),
            vec![Constructor {
                name: "nil".into(),
                ty: Term::pi(
                    "T",
                    Term::Type(0),
                    Term::App(Box::new(Term::Draft(0)), vec![Term::Var(0)]),
                ),
            }],
        ),
    );
    check(
        &env,
        Definition::test(Term::Con {
            ty: Box::new(Term::App(Box::new(vec_type), vec![int64()])),
            index: 0,
        }),
    );
}

#[test]
fn g_bug_06_unresolved_name_stays_free_under_same_named_binder() {
    check(
        &EmptyEnv,
        Definition::test(Term::lam("x", Term::Unresolved(vec!["x".into()]))),
    );
}

#[test]
fn g_bug_06_keyword_store_reference_round_trips() {
    let mut env = SampleEnv::default();
    let reference = env.insert(
        "sample.let",
        Definition::constant(int64(), Term::Lit(Lit::Int64(0))),
    );
    check(&env, Definition::test(reference));
}

fn with_usage(name: &str, usage: Usage, implicit: bool) -> Binder {
    Binder {
        name: name.into(),
        usage,
        implicit,
    }
}

/// Every usage and implicitness, on every binding form: all are hashed.
#[test]
fn binder_flags_round_trip_on_every_form() {
    for usage in [Usage::Zero, Usage::One, Usage::Many] {
        for implicit in [false, true] {
            let b = || with_usage("x", usage, implicit);
            let dom = || Box::new(int64());
            let var = || Box::new(Term::Var(0));
            for domain in [None, Some(dom())] {
                check(
                    &EmptyEnv,
                    Definition::test(Term::Lam {
                        binder: b(),
                        domain: domain.clone(),
                        body: var(),
                    }),
                );
                check(
                    &EmptyEnv,
                    Definition::test(Term::Let {
                        binder: b(),
                        ty: domain,
                        value: Box::new(Term::Lit(Lit::Int64(1))),
                        body: var(),
                    }),
                );
            }
            let pi = Term::Pi {
                binder: b(),
                domain: dom(),
                codomain: dom(),
            };
            check(&EmptyEnv, Definition::test(pi.clone()));
            // `function f(x)`: the flags are the type's, the lambda is plain.
            let text = check(
                &EmptyEnv,
                Definition::method(pi, Term::lam("x", Term::Var(0))),
            );
            assert!(text.starts_with("function review("), "{text}");
            check(
                &EmptyEnv,
                Definition::test(Term::Match {
                    scrutinee: Box::new(Term::Lit(Lit::Int64(0))),
                    data: None,
                    motive: None,
                    cases: vec![Case {
                        constructor: 0,
                        binders: vec![b(), Binder::named("y")],
                        body: Term::Var(1),
                    }],
                }),
            );
            check(
                &EmptyEnv,
                Definition {
                    kind: Kind::Rule,
                    ty: None,
                    body: Body::Rule {
                        vars: vec![b(), Binder::named("y")],
                        head: Term::Var(1),
                        premises: vec![Term::Var(0)],
                        weight: None,
                    },
                },
            );
        }
    }
}

#[test]
fn a_usage_marker_reads_the_same_inside_and_outside_braces() {
    let id = |src: &str| {
        let (items, _) = parse_text(&EmptyEnv, "", src, Limits::default()).unwrap();
        normalise(items[0].definition()).id
    };
    assert_eq!(
        id("test t = {@many x::Int64} -> x"),
        id("test t = @many {x::Int64} -> x")
    );
    assert_eq!(
        id("function f({@many x::Int64})::Int64\n x\nend"),
        id("function f(@many {x::Int64})::Int64\n x\nend")
    );
    assert_ne!(
        id("test t = {@many x::Int64} -> x"),
        id("test t = {x::Int64} -> x")
    );
    assert_eq!(
        id("test t = {@erased x::Int64} -> x"),
        id("test t = {x::Int64} -> x")
    );
}

#[test]
fn a_motive_prints_after_the_data_type() {
    let mut env = SampleEnv::default();
    let data = env.insert(
        "sample.Bool",
        Definition::data(
            Term::Type(0),
            ["true", "false"]
                .map(|n| Constructor {
                    name: n.into(),
                    ty: Term::Draft(0),
                })
                .to_vec(),
        ),
    );
    let case = |constructor, v| Case {
        constructor,
        binders: vec![],
        body: Term::Lit(Lit::Int64(v)),
    };
    let text = check(
        &env,
        Definition::test(Term::Match {
            scrutinee: Box::new(Term::Con {
                ty: Box::new(data.clone()),
                index: 1,
            }),
            data: Some(Box::new(data)),
            motive: Some(Box::new(Term::lam("_", int64()))),
            cases: vec![case(0, 1), case(1, 0)],
        }),
    );
    assert_eq!(
        text,
        "test review = match Bool.`false` :: Bool @motive(_ -> Int64)\n    `true` => 1\n    `false` => 0\nend\n"
    );
}

/// Constructor names are display data, so the id does not show their loss:
/// the names themselves are compared.
#[test]
fn constructor_names_survive_whatever_they_are() {
    let names = ["true", "c", "a b", "", "`+`", "c"];
    let def = Definition::data(
        Term::Type(0),
        names
            .map(|n| Constructor {
                name: n.into(),
                ty: Term::Draft(0),
            })
            .to_vec(),
    );
    let text = check(&EmptyEnv, def);
    let (items, _) = parse_text(&EmptyEnv, "sample", &text, Limits::default()).unwrap();
    let Body::Constructors(cs) = &items[0].definition().body else {
        panic!("not a data type");
    };
    let back: Vec<&str> = cs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(back, names);
}

#[test]
fn field_and_primitive_names_round_trip() {
    let fields = ["end", "x", "a b", "", "`+`"];
    check(
        &EmptyEnv,
        Definition {
            kind: Kind::Layout,
            ty: None,
            body: Body::Fields(
                fields
                    .map(|n| Field {
                        name: n.into(),
                        ty: int64(),
                    })
                    .to_vec(),
            ),
        },
    );
    for n in ["add", "let", "llvm.add", ""] {
        check(&EmptyEnv, Definition::test(Term::Prim(n.into())));
    }
}

#[test]
fn unresolved_names_round_trip_whatever_they_are() {
    for path in [
        vec!["let"],
        vec!["a", "end"],
        vec!["`+.`"],
        vec!["ops", "`.`"],
        vec!["a b"],
        vec!["a.b"],
        vec!["`let`"],
        vec!["_"],
        vec![""],
        vec![],
    ] {
        let t = Term::Unresolved(path.iter().map(|s| s.to_string()).collect());
        check(&EmptyEnv, Definition::test(t.clone()));
        check(&EmptyEnv, Definition::test(Term::lam("_", t)));
    }
    // The binder moves out of the way; the name stays as written.
    let t = Term::lam("x", Term::Unresolved(vec!["x".into()]));
    assert_eq!(
        check(&EmptyEnv, Definition::test(t)),
        "test review = x_1 -> x\n"
    );
    let t = Term::lam(
        "x",
        Term::App(
            Box::new(Term::Unresolved(vec!["x".into()])),
            vec![Term::Var(0)],
        ),
    );
    assert_eq!(
        check(&EmptyEnv, Definition::test(t)),
        "test review = x_1 -> x(x_1)\n"
    );
}

/// An unresolved name the store knows by now is printed as it is: saving
/// the text resolves it. This is on purpose, and the one case in which an
/// unchanged text gives another id (SPEC-005 §5).
#[test]
fn an_unresolved_name_resolves_once_the_store_has_it() {
    let mut env = SampleEnv::default();
    let one = env.insert(
        "sample.one",
        Definition::constant(int64(), Term::Lit(Lit::Int64(1))),
    );
    let def = Definition::test(Term::Unresolved(vec!["one".into()]));
    let item = ToPrint {
        name: "review",
        def: &def,
        id: None,
        index: 0,
        relation: false,
    };
    let text = print(&env, "sample", &Profile::julia(), &[item]);
    assert_eq!(text, "test review = one\n");
    let (items, _) = parse_text(&env, "sample", &text, Limits::default()).unwrap();
    assert_eq!(*items[0].definition(), Definition::test(one));
}

#[test]
fn a_keyword_names_a_definition() {
    let def = Definition::constant(int64(), Term::Lit(Lit::Int64(0)));
    let item = ToPrint {
        name: "let",
        def: &def,
        id: None,
        index: 0,
        relation: false,
    };
    let text = print(&EmptyEnv, "", &Profile::julia(), &[item]);
    assert_eq!(text, "const `let`::Int64 = 0\n");
    let (items, _) = parse_text(&EmptyEnv, "", &text, Limits::default()).unwrap();
    assert_eq!(items[0].name(), "let");
}

#[test]
fn hashes_start_a_comment_unless_an_id_follows() {
    let id = "0123456789abcdef".repeat(4);
    let src = format!("# one\n## two\n### three\ntest t = ##{id} ## é\n##\n");
    let (items, _) = parse_text(&EmptyEnv, "", &src, Limits::default()).unwrap();
    let nominal = Term::Nominal(id.parse().unwrap());
    assert_eq!(*items[0].definition(), Definition::test(nominal));
}

#[test]
fn literals_out_of_range_are_errors() {
    for src in [
        "9223372036854775808",
        "-9223372036854775809",
        "1 - 9223372036854775808",
        "18446744073709551616",
        "Type{4294967296}",
        "@member(4294967296)",
        "@con(Int64, 4294967296)",
        "match 0\n @ctor(4294967296) => 1\nend",
        "'''",
        "``",
        "`a b`",
    ] {
        let text = format!("test t = {src}\n");
        assert!(
            parse_text(&EmptyEnv, "", &text, Limits::default()).is_err(),
            "{src} was accepted"
        );
    }
}

#[test]
fn a_span_inside_a_character_has_a_position() {
    let d = sophialang_syntax::Diagnostic::error(sophialang_syntax::Span::new(3, 3), "x");
    assert_eq!(d.line_col("a\né"), (2, 1));
}

#[test]
fn a_rule_weight_is_a_number() {
    let rule = |w: &str| {
        let text = format!("rule r(X) @weight({w}) = X\n");
        parse_text(&EmptyEnv, "", &text, Limits::default())
    };
    for ok in ["1", "-2", "0.9", "NaN"] {
        assert!(rule(ok).is_ok(), "{ok} was refused");
    }
    for bad in ["\"foo\"", "true", "'c'", "X"] {
        assert!(rule(bad).is_err(), "{bad} was accepted");
    }
}
