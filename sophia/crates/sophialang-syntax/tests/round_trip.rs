//! Round trip (SPEC-005 §5, rule 2): printing a definition in an editable
//! profile and parsing the text back gives the same content id, and printing
//! again gives the same text.

use std::collections::HashMap;

use proptest::prelude::*;
use sophia_hash::{Digest, Record};
use sophialang_core::samples::{program, sample_nominal};
use sophialang_core::*;
use sophialang_syntax::*;

/// A store-like environment built from the sample program.
struct SampleEnv {
    names: HashMap<String, Found>,
    records: HashMap<Digest, Record>,
}

impl SampleEnv {
    fn new() -> (Self, Vec<(&'static str, Record)>) {
        let (names, defs): (Vec<_>, Vec<Definition>) = program().into_iter().unzip();
        let records = normalise_batch(&defs, &mut Default::default()).unwrap();
        let mut env = SampleEnv {
            names: HashMap::new(),
            records: HashMap::new(),
        };
        for (n, r) in names.iter().zip(&records) {
            env.names.insert(n.to_string(), Found::Content(r.id));
            env.records.insert(r.id, r.clone());
        }
        for (n, _, id) in samples::nominals() {
            env.names.insert(n.to_string(), Found::Nominal(id));
        }
        (env, names.into_iter().zip(records).collect())
    }
}

impl Env for SampleEnv {
    fn lookup(&self, path: &str) -> Option<Found> {
        self.names.get(path).copied()
    }
    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        let d = definition_of(self.records.get(data)?).ok()?;
        match d.body {
            Body::Constructors(cs) => Some(cs.into_iter().map(|c| c.name).collect()),
            _ => None,
        }
    }
    fn names_of(&self, target: &Digest) -> Vec<String> {
        let mut v: Vec<String> = self
            .names
            .iter()
            .filter(|(_, f)| matches!(f, Found::Content(d) | Found::Nominal(d) if d == target))
            .map(|(n, _)| n.clone())
            .collect();
        v.sort();
        v
    }
}

fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap()
}

/// Prints the records (one recursive group, or one definition), parses the
/// text, normalises the result and checks ids and idempotence.
fn check(env: &SampleEnv, profile: &Profile, group: &[(&str, &Record)]) -> String {
    let defs: Vec<Definition> = group
        .iter()
        .map(|(_, r)| definition_of(r).unwrap())
        .collect();
    let items: Vec<ToPrint> = group
        .iter()
        .zip(&defs)
        .map(|((n, r), d)| ToPrint {
            name: short(n),
            def: d,
            id: Some(r.id),
            index: r.index,
            nominal: false,
        })
        .collect();
    let text = print(env, "sample", profile, &items);
    let (parsed, _warnings) = parse_text(env, "sample", &text, Limits::default())
        .unwrap_or_else(|e| panic!("{} did not parse:\n{text}\n{e:?}", profile.name));
    let parsed_defs: Vec<Definition> = parsed.iter().map(|i| i.definition().clone()).collect();
    let rehashed = normalise_batch(&parsed_defs, &mut Default::default()).unwrap();
    for ((n, r), h) in group.iter().zip(&rehashed) {
        assert_eq!(
            h.id, r.id,
            "{} changed under a round trip in {}:\n{text}",
            n, profile.name
        );
    }
    // Printing the parsed result again gives the same text.
    let again: Vec<ToPrint> = group
        .iter()
        .zip(&parsed_defs)
        .zip(&rehashed)
        .map(|(((n, _), d), h)| ToPrint {
            name: short(n),
            def: d,
            id: Some(h.id),
            index: h.index,
            nominal: false,
        })
        .collect();
    assert_eq!(
        print(env, "sample", profile, &again),
        text,
        "printing is not idempotent"
    );
    text
}

#[test]
fn the_sample_program_round_trips_in_julia_and_rust() {
    let (env, named) = SampleEnv::new();
    for profile in [Profile::julia(), Profile::built_in("rust").unwrap()] {
        let mut done = vec![false; named.len()];
        for i in 0..named.len() {
            if done[i] {
                continue;
            }
            let comp = named[i].1.component;
            let mut group: Vec<(&str, &Record)> = named
                .iter()
                .enumerate()
                .filter(|(_, (_, r))| {
                    r.component == comp && r.id != named[6].1.id
                        || (r.component == comp && r.id == named[i].1.id)
                })
                .map(|(k, (n, r))| {
                    done[k] = true;
                    (*n, r)
                })
                .collect();
            group.dedup_by_key(|(_, r)| r.id);
            group.sort_by_key(|(_, r)| r.index);
            check(&env, &profile, &group);
        }
    }
}

#[test]
fn the_julia_text_reads_like_julia() {
    let (env, named) = SampleEnv::new();
    let add = named.iter().find(|(n, _)| *n == "sample.add").unwrap();
    let text = check(&env, &Profile::julia(), &[(add.0, &add.1)]);
    assert_eq!(
        text,
        "function add(a::Nat, b::Nat)::Nat\n    match a :: Nat\n        zero => b\n        succ(k) => Nat.succ(add(k, b))\n    end\nend\n"
    );
    let rust = check(
        &env,
        &Profile::built_in("rust").unwrap(),
        &[(add.0, &add.1)],
    );
    assert!(
        rust.starts_with("fn add(a: Nat, b: Nat) -> Nat {\n"),
        "{rust}"
    );

    let even: Vec<(&str, &Record)> = named
        .iter()
        .filter(|(n, _)| *n == "sample.even" || *n == "sample.odd")
        .map(|(n, r)| (*n, r))
        .collect();
    let mut even = even;
    even.sort_by_key(|(_, r)| r.index);
    let text = check(&env, &Profile::julia(), &even);
    assert!(
        text.contains("odd(k)") && text.contains("even(k)"),
        "{text}"
    );

    let rule = named
        .iter()
        .find(|(n, _)| *n == "sample.ancestor_step")
        .unwrap();
    let text = check(&env, &Profile::julia(), &[(rule.0, &rule.1)]);
    assert_eq!(
        text,
        "rule ancestor_step(X, Y, Z) @weight(0.9) = ancestor(X, Z) :- parent(X, Y), ancestor(Y, Z)\n"
    );

    let double = named.iter().find(|(n, _)| *n == "sample.double").unwrap();
    assert_eq!(
        check(&env, &Profile::julia(), &[(double.0, &double.1)]),
        "function double(x::Int64)::Int64\n    x + x\nend\n"
    );
}

#[test]
fn relations_print_from_their_signature() {
    let (env, named) = SampleEnv::new();
    let sig = definition_of(&named[6].1).unwrap();
    let text = print(
        &env,
        "sample",
        &Profile::julia(),
        &[ToPrint {
            name: "parent",
            def: &sig,
            id: None,
            index: 0,
            nominal: true,
        }],
    );
    assert_eq!(text, "relation parent::Nat --> Nat --> Prop\n");
    let (items, _) = parse_text(&env, "sample", &text, Limits::default()).unwrap();
    assert!(
        matches!(&items[0], Item::Relation { name, signature } if name == "parent" && *signature == sig)
    );
    assert_ne!(
        sample_nominal("sample.parent"),
        sample_nominal("sample.ancestor")
    );
}

#[test]
fn errors_and_warnings_have_ranges() {
    let env = EmptyEnv;
    let e = parse_text(
        &env,
        "",
        "function f(x::Int64)::Int64\n    x +\nend\n",
        Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.len(), 1);
    assert!(e[0].span.start > 0, "{:?}", e[0]);
    let (items, warnings) = parse_text(
        &env,
        "",
        "const c::Int64 = math.sqrt(2)\n",
        Limits::default(),
    )
    .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].message.contains("math.sqrt"));
    let long = "const c::Int64 = ".to_string() + &"(".repeat(300) + "1" + &")".repeat(300);
    assert!(
        parse_text(&env, "", &long, Limits::default()).is_ok(),
        "depth is not limited (SP-015)"
    );
    let many = Limits {
        max_nodes: 100,
        ..Limits::default()
    };
    let e = parse_text(
        &env,
        "",
        &format!("const c::Int64 = {}", vec!["1"; 200].join(" + ")),
        many,
    )
    .unwrap_err();
    assert!(
        e[0].message.contains("expression nodes"),
        "size is: {:?}",
        e[0]
    );
    let big = "x".repeat(600 * 1024);
    assert!(
        parse_text(&env, "", &big, Limits::default()).is_err(),
        "size is bounded"
    );
}

// ---- random terms ----

fn arb_term() -> impl Strategy<Value = Term> {
    let leaf = prop_oneof![
        (0u32..3).prop_map(Term::Var),
        any::<[u8; 32]>().prop_map(|b| Term::Ref(Digest(b))),
        any::<[u8; 32]>().prop_map(|b| Term::Nominal(Digest(b))),
        Just(Term::Nominal(samples::builtin("Int64"))),
        Just(Term::Nominal(samples::builtin("Bool"))),
        (0u32..3).prop_map(Term::Type),
        Just(Term::Prop),
        prop_oneof![any::<i64>(), Just(i64::MIN), Just(i64::MAX), -2i64..3]
            .prop_map(|v| Term::Lit(Lit::Int64(v))),
        any::<u64>().prop_map(|v| Term::Lit(Lit::UInt64(v))),
        any::<f64>().prop_map(|v| Term::Lit(Lit::float(v))),
        any::<String>().prop_map(|s| Term::Lit(Lit::String(s))),
        any::<char>().prop_map(|c| Term::Lit(Lit::Char(c))),
        any::<bool>().prop_map(|b| Term::Lit(Lit::Bool(b))),
        prop_oneof!["[a-z][a-z_]{0,6}", any::<String>()].prop_map(Term::Prim),
        // `a` to `c` are binder names too, the keywords need quotes, and any
        // string is allowed. Not `t`, which is the item, or a built-in: those
        // resolve when the text is read.
        prop::collection::vec(
            prop_oneof![
                "[a-c]",
                "u_[a-z]{1,4}",
                Just("let".to_string()),
                Just("_".to_string()),
                Just("`+.`".to_string()),
                any::<String>().prop_filter("resolves", |s| s != "t"
                    && !resolve::BUILTINS.contains(&s.trim_matches('`')))
            ],
            0..3
        )
        .prop_map(Term::Unresolved),
    ];
    let binder = (
        prop_oneof!["[a-c]", "[a-z]{0,3}"],
        prop_oneof![Just(Usage::Zero), Just(Usage::One), Just(Usage::Many)],
        any::<bool>(),
    )
        .prop_map(|(name, usage, implicit)| Binder {
            name,
            usage,
            implicit,
        });
    leaf.prop_recursive(5, 40, 4, move |inner| {
        let ops = prop_oneof![
            Just("+"),
            Just("-"),
            Just("*"),
            Just("/"),
            Just("=="),
            Just("<="),
            Just("!=")
        ];
        prop_oneof![
            (
                binder.clone(),
                prop::option::of(inner.clone()),
                inner.clone()
            )
                .prop_map(|(binder, domain, body)| Term::Lam {
                    binder,
                    domain: domain.map(Box::new),
                    body: Box::new(body)
                }),
            (inner.clone(), prop::collection::vec(inner.clone(), 0..3))
                .prop_map(|(h, a)| Term::App(Box::new(h), a)),
            (ops, inner.clone(), inner.clone()).prop_map(|(o, l, r)| Term::App(
                Box::new(Term::Nominal(samples::builtin(o))),
                vec![l, r]
            )),
            (binder.clone(), inner.clone(), inner.clone()).prop_map(|(binder, d, c)| Term::Pi {
                binder,
                domain: Box::new(d),
                codomain: Box::new(c)
            }),
            (
                binder.clone(),
                prop::option::of(inner.clone()),
                inner.clone(),
                inner.clone()
            )
                .prop_map(|(binder, ty, v, b)| {
                    Term::Let {
                        binder,
                        ty: ty.map(Box::new),
                        value: Box::new(v),
                        body: Box::new(b),
                    }
                }),
            (
                inner.clone(),
                prop::option::of(inner.clone()),
                prop::option::of(inner.clone()),
                prop::collection::vec(
                    (
                        0u32..3,
                        prop::collection::vec(binder.clone(), 0..3),
                        inner.clone()
                    ),
                    0..3
                )
            )
                .prop_map(|(s, data, motive, cs)| Term::Match {
                    scrutinee: Box::new(s),
                    data: data.map(Box::new),
                    motive: motive.map(Box::new),
                    cases: cs
                        .into_iter()
                        .map(|(constructor, bs, body)| Case {
                            constructor,
                            binders: bs,
                            body
                        })
                        .collect()
                }),
            (inner.clone(), 0u32..3).prop_map(|(t, index)| Term::Con {
                ty: Box::new(t),
                index
            }),
            inner.clone().prop_map(|t| Term::Hole(Box::new(t))),
            inner.clone().prop_map(within),
            inner.prop_map(|t| Term::Unsafe(Aspect::Memory, Box::new(t))),
        ]
    })
}

/// `Type <: t`.
fn within(t: Term) -> Term {
    Term::app(Term::Nominal(samples::builtin("Below")), [t])
}

/// Replaces variables that would be free with a literal, so terms are closed.
fn close(mut t: Term, depth: u32) -> Term {
    close_in(&mut t, depth);
    t
}

fn close_in(t: &mut Term, depth: u32) {
    match t {
        Term::Var(i) if *i >= depth => *t = Term::Lit(Lit::Int64(*i as i64)),
        Term::Lam { domain, body, .. } => {
            if let Some(d) = domain {
                close_in(d, depth);
            }
            close_in(body, depth + 1);
        }
        Term::Pi {
            domain, codomain, ..
        } => {
            close_in(domain, depth);
            close_in(codomain, depth + 1);
        }
        Term::Let {
            ty, value, body, ..
        } => {
            if let Some(t) = ty {
                close_in(t, depth);
            }
            close_in(value, depth);
            close_in(body, depth + 1);
        }
        Term::Match {
            scrutinee,
            data,
            motive,
            cases,
        } => {
            close_in(scrutinee, depth);
            for t in [data, motive].into_iter().flatten() {
                close_in(t, depth);
            }
            for c in cases {
                close_in(&mut c.body, depth + c.binders.len() as u32);
            }
        }
        Term::App(h, args) => {
            close_in(h, depth);
            for a in args {
                close_in(a, depth);
            }
        }
        Term::Con { ty, .. } | Term::Hole(ty) | Term::Unsafe(_, ty) => close_in(ty, depth),
        _ => {}
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(std::env::var("PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(400)))]
    #[test]
    fn random_definitions_round_trip(body in arb_term(), ty in arb_term(), rust in any::<bool>()) {
        let profile = if rust { Profile::built_in("rust").unwrap() } else { Profile::julia() };
        for def in [Definition::test(close(body.clone(), 0)), Definition::method(close(ty, 0), close(body, 0))] {
            let id = normalise_one(&def).unwrap().id;
            let items = [ToPrint { name: "t", def: &def, id: Some(id), index: 0, nominal: false }];
            let text = print(&EmptyEnv, "", &profile, &items);
            // Rust's blocks are braces all the way down: `let` and `match` too.
            prop_assert!(!rust || !text.lines().any(|l| l.trim() == "end" || l.trim_start().starts_with("end)")), "{}", text);
            let parsed = parse_text(&EmptyEnv, "", &text, Limits::default());
            prop_assert!(parsed.is_ok(), "did not parse:\n{}\n{:?}", text, parsed.err());
            let (items2, _) = parsed.unwrap();
            let def2 = items2[0].definition().clone();
            let id2 = normalise_one(&def2).unwrap().id;
            prop_assert_eq!(id, id2, "changed:\n{}\n{:?}\n{:?}", text, def, def2);
            // The printer's own check agrees with this test.
            let checked = print_checked(&EmptyEnv, "", &profile, &items);
            prop_assert_eq!(checked.mismatch, None);
            prop_assert_eq!(&checked.text, &text);
            let again = print(&EmptyEnv, "", &profile, &[ToPrint { name: "t", def: &def2, id: Some(id2), index: 0, nominal: false }]);
            prop_assert_eq!(again, text);
        }
    }
}

fn arb_marks() -> impl Strategy<Value = (Usage, bool)> {
    let usage = prop_oneof![
        3 => Just(Usage::Many),
        1 => Just(Usage::Zero),
        1 => Just(Usage::One)
    ];
    (usage, any::<bool>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(std::env::var("PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(400)))]
    /// A layout, a struct and a `data` with type parameters (B-126). Of the
    /// constructors, `odd` may have other marks than the list.
    #[test]
    fn random_lists_round_trip(
        list in prop::collection::vec(("[a-c]|_|", arb_marks(), arb_term()), 0..4),
        parts in prop::collection::vec(arb_term(), 0..4),
        parent in prop::option::of(arb_term()),
        index in prop::option::of(arb_term()),
        odd in prop::option::weighted(0.3, (0usize..4, 0usize..4, arb_marks())),
        plain in prop::bool::weighted(0.8),
        rust in any::<bool>(),
    ) {
        let profile = if rust { Profile::built_in("rust").unwrap() } else { Profile::julia() };
        let n = list.len() as u32;
        let under = |marks: &dyn Fn(usize) -> (Usage, bool), end: Term| {
            list.iter().enumerate().rev().fold(end, |end, (k, (name, _, domain))| {
                let (usage, implicit) = marks(k);
                Term::Pi {
                    binder: Binder { name: name.clone(), usage, implicit },
                    domain: Box::new(close(domain.clone(), k as u32)),
                    codomain: Box::new(end),
                }
            })
        };
        let parent = parent.map(|p| within(close(p, n)));
        let own = |k: usize| list[k].1;
        let layout = Definition {
            kind: Kind::Layout,
            ty: match n {
                0 => parent.clone(),
                _ => Some(under(&own, parent.clone().unwrap_or(Term::Type(0)))),
            },
            body: Body::Fields(parts.iter().enumerate().map(|(i, t)| Field {
                name: format!("f{i}"),
                ty: close(t.clone(), n),
            }).collect()),
        };
        let end = match (parent, index) {
            (Some(p), _) => p,
            (None, Some(i)) => Term::arrow(close(i, n), Term::Type(0)),
            (None, None) => Term::Type(0),
        };
        let data = Definition {
            kind: Kind::Data,
            ty: Some(under(&|k| if plain { (Usage::Many, false) } else { own(k) }, end)),
            body: Body::Constructors(parts.iter().enumerate().map(|(i, t)| {
                let marks = |k: usize| match odd {
                    Some((c, j, marks)) if (c, j) == (i, k) => marks,
                    _ => own(k),
                };
                let itself = Term::app(Term::Draft(0), (0..n).rev().map(|v| Term::Var(v + 1)));
                Constructor {
                    name: format!("c{i}"),
                    ty: under(&marks, Term::arrow(close(t.clone(), n), itself)),
                }
            }).collect()),
        };
        for (def, nominal) in [(&layout, false), (&layout, true), (&data, false)] {
            let show = |def| print(&EmptyEnv, "", &profile, &[ToPrint { name: "t", def, id: None, index: 0, nominal }]);
            let text = show(def);
            let parsed = parse_text(&EmptyEnv, "", &text, Limits::default());
            prop_assert!(parsed.is_ok(), "did not parse:\n{}\n{:?}", text, parsed.err());
            let again = parsed.unwrap().0[0].definition().clone();
            let id = |d: &Definition| normalise_one(d).unwrap().id;
            prop_assert_eq!(id(def), id(&again), "changed:\n{}\n{:?}\n{:?}", text, def, again);
            prop_assert_eq!(show(&again), text);
        }
    }
}

/// `Term`'s hand-written `Debug` (iterative, SP-015) prints exactly what
/// `#[derive(Debug)]` printed: compared with a mirror type that derives it.
mod debug_like_derive {
    use sophia_hash::{Digest, NominalId};
    use sophialang_core::{Aspect, Binder, Lit, Term};

    #[allow(dead_code)]
    #[derive(Debug)]
    enum M {
        Var(u32),
        Ref(Digest),
        Member(u32),
        Draft(u32),
        Nominal(NominalId),
        Con {
            ty: Box<M>,
            index: u32,
        },
        Lam {
            binder: Binder,
            domain: Option<Box<M>>,
            body: Box<M>,
        },
        App(Box<M>, Vec<M>),
        Pi {
            binder: Binder,
            domain: Box<M>,
            codomain: Box<M>,
        },
        Let {
            binder: Binder,
            ty: Option<Box<M>>,
            value: Box<M>,
            body: Box<M>,
        },
        Match {
            scrutinee: Box<M>,
            data: Option<Box<M>>,
            motive: Option<Box<M>>,
            cases: Vec<Case>,
        },
        Type(u32),
        Prop,
        Lit(Lit),
        Prim(String),
        Hole(Box<M>),
        Unresolved(Vec<String>),
        Unsafe(Aspect, Box<M>),
    }

    #[allow(dead_code)]
    #[derive(Debug)]
    struct Case {
        constructor: u32,
        binders: Vec<Binder>,
        body: M,
    }

    fn m(t: &Term) -> M {
        let b = |t: &Term| Box::new(m(t));
        let ob = |t: &Option<Box<Term>>| t.as_ref().map(|x| Box::new(m(x)));
        match t {
            Term::Var(x) => M::Var(*x),
            Term::Ref(x) => M::Ref(*x),
            Term::Member(x) => M::Member(*x),
            Term::Draft(x) => M::Draft(*x),
            Term::Nominal(x) => M::Nominal(*x),
            Term::Con { ty, index } => M::Con {
                ty: b(ty),
                index: *index,
            },
            Term::Lam {
                binder,
                domain,
                body,
            } => M::Lam {
                binder: binder.clone(),
                domain: ob(domain),
                body: b(body),
            },
            Term::App(h, args) => M::App(b(h), args.iter().map(m).collect()),
            Term::Pi {
                binder,
                domain,
                codomain,
            } => M::Pi {
                binder: binder.clone(),
                domain: b(domain),
                codomain: b(codomain),
            },
            Term::Let {
                binder,
                ty,
                value,
                body,
            } => M::Let {
                binder: binder.clone(),
                ty: ob(ty),
                value: b(value),
                body: b(body),
            },
            Term::Match {
                scrutinee,
                data,
                motive,
                cases,
            } => M::Match {
                scrutinee: b(scrutinee),
                data: ob(data),
                motive: ob(motive),
                cases: cases
                    .iter()
                    .map(|c| Case {
                        constructor: c.constructor,
                        binders: c.binders.clone(),
                        body: m(&c.body),
                    })
                    .collect(),
            },
            Term::Type(x) => M::Type(*x),
            Term::Prop => M::Prop,
            Term::Lit(x) => M::Lit(x.clone()),
            Term::Prim(x) => M::Prim(x.clone()),
            Term::Hole(x) => M::Hole(b(x)),
            Term::Unresolved(x) => M::Unresolved(x.clone()),
            Term::Unsafe(a, x) => M::Unsafe(*a, b(x)),
        }
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(2000))]
        #[test]
        fn same_text_in_both_modes(t in super::arb_term()) {
            proptest::prop_assert_eq!(format!("{t:?}"), format!("{:?}", m(&t)));
            proptest::prop_assert_eq!(format!("{t:#?}"), format!("{:#?}", m(&t)));
        }
    }
}

/// Abstract types, parents and bounds print as they are written.
/// The definitions of `text`, and `text` as `p` prints it.
fn printed(p: &Profile, text: &str) -> (Vec<Definition>, String) {
    let (items, warnings) = parse_text(&EmptyEnv, "", text, Limits::default())
        .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let defs: Vec<ToPrint> = items
        .iter()
        .enumerate()
        .map(|(i, it)| ToPrint {
            name: it.name(),
            def: it.definition(),
            id: None,
            index: i as u32,
            nominal: it.nominal_kind().is_some(),
        })
        .collect();
    let shown = print(&EmptyEnv, "", p, &defs);
    let defs = items.iter().map(|i| i.definition().clone()).collect();
    (defs, shown)
}

/// The type parameters of a `struct` and a `data` (B-126), in both profiles.
#[test]
fn type_parameters_print_as_written() {
    let text = "abstract Seq::Type --> Type

struct Dual(T<:Real) <: Real
    value::T
    slope::T
end

struct Quiet({T<:Real})
    value::T
end

struct Cell(T::Type, U<:Seq(T)) <: Seq(T)
    held::U
end

struct Tag(T::Type)
end

layout Pair(A::Type) <: Seq(A)
    a::A
end

data Tree(A::Type) <: Seq(A)
    leaf::Tree(A)
    node::Tree(A) --> A --> Tree(A) --> Tree(A)
end

data Maybe({A::Type})
    none::Maybe(A)
    some::A --> Maybe(A)
end

data Sized(A::Type)::Int64 --> Type
    empty::Sized(A, 0)
end

function first({A::Type}, x::Maybe(A), other::A)::A
    match x :: Maybe(A)
        none(_) => other
        some(_, a) => a
    end
end

const d::Dual(Float64) = Dual(Float64, 1.5, 2.0)
";
    let (defs, shown) = printed(&Profile::julia(), text);
    assert_eq!(shown, text);
    let rust = Profile::built_in("rust").unwrap();
    let (_, braces) = printed(&rust, text);
    for line in [
        "struct Dual(T<:Real) <: Real {",
        "struct Quiet({T<:Real}) {",
        "data Maybe({A: Type}) {",
    ] {
        assert!(braces.contains(line), "{line}\n{braces}");
    }
    let (again, twice) = printed(&rust, &braces);
    assert_eq!(again, defs);
    assert_eq!(twice, braces);
}

/// The list of a `data` is another way to write the types of its
/// constructors: the content id is the same.
#[test]
fn a_list_is_the_long_form() {
    let id = |text: &str| {
        let (items, _) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
        let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
        normalise_batch(&defs, &mut Default::default()).unwrap()[0].id
    };
    for (list, long) in [
        (
            "data List({A::Type})\n nil::List(A)\n cons::A --> List(A) --> List(A)\nend\n",
            "data List::Type --> Type\n nil::{A::Type} --> List(A)\n cons::{A::Type} --> A --> List(A) --> List(A)\nend\n",
        ),
        (
            "data Array(A::Type)\n empty::Array(A)\nend\n",
            "data Array::Type --> Type\n empty::(A::Type) --> Array(A)\nend\n",
        ),
        (
            "data Vec(A<:Real)::Int64 --> Type\n empty::Vec(A, 0)\nend\n",
            "data Vec::(A<:Real) --> Int64 --> Type\n empty::(A<:Real) --> Vec(A, 0)\nend\n",
        ),
    ] {
        assert_eq!(id(list), id(long), "{list}");
    }
    let kept = id("data L(A::Type)\n nil::L(A)\nend\n");
    assert_ne!(kept, id("data L({A::Type})\n nil::L(A)\nend\n"));
    // Constructors that do not share a list keep the long form.
    for cases in [
        "    a::(A::Type) --> M(A)\n    b::{A::Type} --> M(A)\n",
        "    a::(A<:Real) --> M(A)\n",
        "    a::Type --> M(Int64)\n",
        "    a::(A::Type) --> (B::Type) --> M(B)\n",
    ] {
        let long = format!("data M::Type --> Type\n{cases}end\n");
        assert_eq!(printed(&Profile::julia(), &long).1, long);
    }
}

#[test]
fn a_type_parameter_needs_a_type() {
    for kind in ["struct", "data", "layout"] {
        let e = parse_text(
            &EmptyEnv,
            "",
            &format!("{kind} W(T)\nend\n"),
            Limits::default(),
        );
        let e = format!("{:?}", e.unwrap_err());
        assert!(e.contains("the type parameter `T` needs a type"), "{e}");
        let e = parse_text(
            &EmptyEnv,
            "",
            &format!("{kind} W()\nend\n"),
            Limits::default(),
        );
        assert!(e.is_err(), "{kind}");
    }
}

/// Each constructor has a copy of the list, which the limit counts.
#[test]
fn a_long_list_with_many_constructors_is_refused() {
    let list: Vec<String> = (0..300).map(|i| format!("T{i}::Type")).collect();
    let cases: String = (0..300).map(|i| format!("    c{i}::Int64\n")).collect();
    let text = format!("data D({})\n{cases}end\n", list.join(", "));
    let limits = |nodes| Limits {
        max_nodes: nodes,
        ..Limits::default()
    };
    assert!(parse_text(&EmptyEnv, "", &text, limits(20_000)).is_err());
    assert!(parse_text(&EmptyEnv, "", &text, limits(2_000_000)).is_ok());
}

#[test]
fn abstract_types_print_as_written() {
    let text = "abstract Shape

abstract Round <: Shape

abstract Seq::Type --> Type

abstract Sorted::(A::Type) --> Type <: Seq(A)

struct Circle <: Round
    r::Float64
end

layout Pair <: Shape
    a::Int64
end

data Vec(A::Type) <: Seq(A)
    empty::Vec(A)
end

function total({T<:Real}, xs::Seq(T))::T
    ?(T)
end

function zero(T<:Float64)::(A<:T) --> {@many B<:A} --> Type <: B
    (C<:T) -> C
end
";
    let kinds = |items: &[sophialang_syntax::Item]| -> Vec<Option<&str>> {
        items
            .iter()
            .map(|i| i.nominal_kind().map(|k| k.as_str()))
            .collect()
    };
    let (items, warnings) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (nominal, content) = (Some("abstract"), None);
    let expected = [
        nominal,
        nominal,
        nominal,
        nominal,
        Some("struct"),
        content,
        content,
        content,
        content,
    ];
    assert_eq!(kinds(&items), expected);
    let shown = |p: &Profile, items: &[sophialang_syntax::Item]| {
        let defs: Vec<ToPrint> = items
            .iter()
            .enumerate()
            .map(|(i, it)| ToPrint {
                name: it.name(),
                def: it.definition(),
                id: None,
                index: i as u32,
                nominal: it.nominal_kind().is_some(),
            })
            .collect();
        print(&EmptyEnv, "", p, &defs)
    };
    assert_eq!(shown(&Profile::julia(), &items), text);
    // In Rust's form it is the same program.
    let rust = Profile::built_in("rust").unwrap();
    let braces = shown(&rust, &items);
    assert!(braces.contains("abstract Round <: Shape;"), "{braces}");
    assert!(braces.contains("struct Circle <: Round {"), "{braces}");
    assert!(
        braces.contains("fn total({T<:Real}, xs: Seq(T)) -> T"),
        "{braces}"
    );
    let (again, _) = parse_text(&EmptyEnv, "", &braces, Limits::default()).unwrap();
    let defs = |items: &[sophialang_syntax::Item]| -> Vec<Definition> {
        items.iter().map(|i| i.definition().clone()).collect()
    };
    assert_eq!(kinds(&again), expected);
    assert_eq!(defs(&again), defs(&items));
    // A bound is not a name of the text's.
    let own = "const Below::Int64 = 1\nfunction f({T<:Real}, x::T)::T\n    x\nend\n";
    let (items, _) = parse_text(&EmptyEnv, "", own, Limits::default()).unwrap();
    let ty = items[1].definition().ty.clone().unwrap();
    let Term::Pi { domain, .. } = &ty else {
        panic!("{ty:?}")
    };
    assert_eq!(**domain, within(Term::Nominal(samples::builtin("Real"))));
    for bad in [
        "abstract\n",
        "struct A <:\nend\n",
        "const x::Int64 <: Real = 1\n",
    ] {
        assert!(
            parse_text(&EmptyEnv, "", bad, Limits::default()).is_err(),
            "{bad}"
        );
    }
}
