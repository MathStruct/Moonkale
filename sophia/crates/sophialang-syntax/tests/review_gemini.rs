//! Round-trip claims of the Gemini review of 2026-12-04 (G-BUG-02 to 06),
//! one test per claim, written from SPEC-005 §5 rule 2 (print, parse back:
//! same id, same text). The ignored ones that name B-097 fail today: they
//! are the regression tests of that task, which removes their `ignore`.
//! The two ignored as "not reproduced" passed.

//! Gemini review cases for SPEC-005 §5, rule 2.

use std::collections::HashMap;

use sophia_hash::{Digest, Record};
use sophialang_core::{
    Binder, Body, Case, Constructor, Definition, Lit, Term, Usage, definition_of, normalise_batch,
    samples,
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

fn check(env: &dyn Env, def: Definition) {
    let profile = Profile::julia();
    let original = normalise(&def);
    let render = |def, record: &Record| {
        print(
            env,
            "sample",
            &profile,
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
}

fn int64() -> Term {
    Term::Nominal(samples::builtin("Int64"))
}

#[test]
#[ignore = "reproduces G-BUG-02, open: B-097"]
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
#[ignore = "reproduces G-BUG-03, open: B-097"]
fn g_bug_03_minimum_int64_round_trips() {
    check(&EmptyEnv, Definition::test(Term::Lit(Lit::Int64(i64::MIN))));
}

#[test]
#[ignore = "reproduces G-BUG-04, open: B-097"]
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
#[ignore = "not reproduced: the printer uses explicit syntax for lambdas with non-default binder flags"]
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
#[ignore = "reproduces G-BUG-05, open: B-097"]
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
#[ignore = "reproduces G-BUG-05, open: B-097"]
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
#[ignore = "not reproduced: applied constructor types print as @con(Vec(Int64), 0)"]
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
#[ignore = "reproduces G-BUG-06, open: B-097"]
fn g_bug_06_unresolved_name_stays_free_under_same_named_binder() {
    check(
        &EmptyEnv,
        Definition::test(Term::lam("x", Term::Unresolved(vec!["x".into()]))),
    );
}

#[test]
#[ignore = "reproduces G-BUG-06, open: B-097"]
fn g_bug_06_keyword_store_reference_round_trips() {
    let mut env = SampleEnv::default();
    let reference = env.insert(
        "sample.let",
        Definition::constant(int64(), Term::Lit(Lit::Int64(0))),
    );
    check(&env, Definition::test(reference));
}
