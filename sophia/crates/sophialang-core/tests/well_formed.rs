//! Every rule of SPEC-003 §7 has a definition that breaks it, and one that
//! keeps it.

use sophia_hash::Digest;
use sophialang_core::samples::{builtin, program};
use sophialang_core::well_formed::Callee;
use sophialang_core::{
    Aspect, Binder, Body, Case, Checker, Constructor, Definition, Fault, Field, Kind, Lit, Records,
    Term, Usage, normalise_batch,
};

/// The faults of the last definition of a batch.
fn faults(defs: Vec<Definition>) -> Vec<Fault> {
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    let id = records.last().unwrap().id;
    let all = Records::new(&records);
    Checker::new(&all).check(&id)
}

fn d(i: u32) -> Term {
    Term::Draft(i)
}
fn v(i: u32) -> Term {
    Term::Var(i)
}
fn int() -> Term {
    Term::Nominal(builtin("Int64"))
}
fn bool_t() -> Term {
    Term::Nominal(builtin("Bool"))
}
fn one() -> Term {
    Term::Lit(Lit::Int64(1))
}
fn con(ty: Term, index: u32) -> Term {
    Term::Con {
        ty: Box::new(ty),
        index,
    }
}
fn pi0(name: &str, domain: Term, codomain: Term) -> Term {
    Term::Pi {
        binder: Binder::implicit(name),
        domain: Box::new(domain),
        codomain: Box::new(codomain),
    }
}
fn with_usage(name: &str, usage: Usage) -> Binder {
    Binder {
        usage,
        ..Binder::named(name)
    }
}
fn lam(b: Binder, body: Term) -> Term {
    Term::Lam {
        binder: b,
        domain: None,
        body: Box::new(body),
    }
}
fn matching(on: Term, data: Term, cases: Vec<(u32, usize, Term)>) -> Term {
    Term::Match {
        scrutinee: Box::new(on),
        data: Some(Box::new(data)),
        motive: None,
        cases: cases
            .into_iter()
            .map(|(constructor, n, body)| Case {
                constructor,
                binders: (0..n).map(|i| Binder::named(format!("f{i}"))).collect(),
                body,
            })
            .collect(),
    }
}

/// 0: `Pair` with `pair :: {A} --> A --> A --> Pair(A)`.
/// 1: `id({A::Type}, x::A)::A`.
fn lib() -> Vec<Definition> {
    vec![
        Definition::data(
            Term::arrow(Term::Type(0), Term::Type(0)),
            vec![Constructor {
                name: "pair".into(),
                ty: pi0(
                    "A",
                    Term::Type(0),
                    Term::arrow(v(0), Term::arrow(v(1), Term::app(d(0), [v(2)]))),
                ),
            }],
        ),
        Definition::method(
            pi0("A", Term::Type(0), Term::arrow(v(0), v(1))),
            Term::lam("A", Term::lam("x", v(0))),
        ),
    ]
}

/// The faults of one more definition after [`lib`].
fn after_lib(def: Definition) -> Vec<Fault> {
    let mut all = lib();
    all.push(def);
    faults(all)
}

fn pair_name() -> Callee {
    Callee::Constructor("pair".into())
}

fn constant(t: Term) -> Vec<Fault> {
    after_lib(Definition::constant(Term::Nominal(builtin("Any")), t))
}

#[test]
fn the_sample_and_the_library_are_well_formed() {
    let defs: Vec<Definition> = program().into_iter().map(|p| p.1).collect();
    for batch in [defs, lib()] {
        let records = normalise_batch(&batch, &mut Default::default()).unwrap();
        let all = Records::new(&records);
        let mut c = Checker::new(&all);
        for r in &records {
            assert_eq!(c.check(&r.id), [], "{r:?}");
        }
    }
}

#[test]
fn shape() {
    let real = Term::app(
        Term::Nominal(builtin("Below")),
        [Term::Nominal(builtin("Real"))],
    );
    let terms = [None, Some(int()), Some(real)];
    let bodies = [
        Body::None,
        Body::Term(one()),
        Body::Constructors(Vec::new()),
        Body::Fields(Vec::new()),
        Body::Rule {
            vars: Vec::new(),
            head: int(),
            premises: Vec::new(),
            weight: None,
        },
    ];
    let mut good = Vec::new();
    for kind in Kind::ALL {
        for ty in &terms {
            for (i, body) in bodies.iter().enumerate() {
                let f = faults(vec![Definition {
                    kind,
                    ty: ty.clone(),
                    body: body.clone(),
                }]);
                match f[..] {
                    [] => good.push((kind, terms.iter().position(|t| t == ty).unwrap(), i)),
                    [Fault::Shape { kind: k, .. }] => assert_eq!(k, kind),
                    // `Int64` says no parent.
                    [Fault::NoParent] => {
                        assert!(matches!(kind, Kind::Layout | Kind::Abstract) && *ty == terms[1])
                    }
                    _ => panic!("{f:?}"),
                }
            }
        }
    }
    let expected = [
        (Kind::Method, 1, 1),
        (Kind::Method, 2, 1),
        (Kind::Constant, 1, 1),
        (Kind::Constant, 2, 1),
        (Kind::Data, 1, 2),
        (Kind::Data, 2, 2),
        (Kind::Layout, 0, 3),
        (Kind::Layout, 2, 3),
        (Kind::Abstract, 2, 0),
        (Kind::Relation, 1, 0),
        (Kind::Relation, 2, 0),
        (Kind::Rule, 0, 4),
        (Kind::Test, 0, 1),
        (Kind::Postulate, 1, 0),
        (Kind::Postulate, 2, 0),
    ];
    assert_eq!(good, expected);
}

#[test]
fn weights_are_numbers() {
    let rule = |weight| {
        faults(vec![Definition {
            kind: Kind::Rule,
            ty: None,
            body: Body::Rule {
                vars: vec![Binder::named("X")],
                head: Term::app(int(), [v(0)]),
                premises: vec![v(1)],
                weight: Some(weight),
            },
        }])
    };
    assert_eq!(rule(Lit::float(0.5)), [Fault::Unbound(1)]);
    for bad in [
        Lit::Bool(true),
        Lit::String("a".into()),
        Lit::float(f64::NAN),
    ] {
        assert_eq!(rule(bad), [Fault::Weight, Fault::Unbound(1)]);
    }
}

#[test]
fn scoping() {
    assert_eq!(constant(v(0)), [Fault::Unbound(0)]);
    assert_eq!(constant(Term::lam("x", v(0))), []);
    assert_eq!(constant(Term::lam("x", v(1))), [Fault::Unbound(1)]);
    // A sibling's binder does not reach over.
    let t = Term::app(Term::lam("x", Term::lam("y", v(1))), [v(0)]);
    assert_eq!(constant(t), [Fault::Unbound(0)]);
    let nowhere = Digest::of(b"nowhere");
    assert_eq!(constant(Term::Ref(nowhere)), [Fault::Missing(nowhere)]);
    assert_eq!(constant(Term::Member(3)), [Fault::NoMember(3)]);
}

#[test]
fn constructors_and_cases() {
    let pair = |ty| Term::app(con(d(0), 0), [ty, one(), one()]);
    assert_eq!(constant(pair(int())), []);
    let none = Fault::NoConstructor { index: 1, of: 1 };
    assert_eq!(constant(con(d(0), 1)), std::slice::from_ref(&none));
    assert_eq!(constant(con(d(1), 0)), [Fault::NotData]);
    assert_eq!(constant(con(int(), 0)), [Fault::NotData]);
    assert_eq!(constant(con(bool_t(), 1)), [Fault::BoolConstructor]);
    let on = |cases| constant(matching(pair(int()), d(0), cases));
    assert_eq!(on(vec![(0, 3, v(0))]), []);
    assert_eq!(on(vec![(1, 0, one())]), [none]);
    assert_eq!(
        on(vec![(0, 2, v(0))]),
        [Fault::Fields {
            constructor: pair_name(),
            expected: 3,
            found: 2
        }]
    );
    assert_eq!(
        on(vec![(0, 3, v(0)), (0, 3, v(1))]),
        [Fault::SameCase(pair_name())]
    );
    let yes = || Term::Lit(Lit::Bool(true));
    let on = |cases| constant(matching(yes(), bool_t(), cases));
    assert_eq!(on(vec![(0, 0, one()), (1, 0, one())]), []);
    assert_eq!(
        on(vec![(2, 0, one())]),
        [Fault::NoConstructor { index: 2, of: 2 }]
    );
    assert!(matches!(
        on(vec![(1, 1, one())])[..],
        [Fault::Fields { .. }]
    ));
}

#[test]
fn structs_have_the_fields_of_their_layout() {
    let point = sophialang_core::named_nominal("struct", "point");
    let point_t = || Term::Nominal(point);
    let field = |n: &str| Field {
        name: n.into(),
        ty: int(),
    };
    let layout = Definition {
        kind: Kind::Layout,
        ty: None,
        body: Body::Fields(vec![field("x"), field("y")]),
    };
    let check = |t: Term, known: bool| {
        let defs = [layout.clone(), Definition::constant(int(), t)];
        let records = normalise_batch(&defs, &mut Default::default()).unwrap();
        let mut all = Records::new(&records);
        if known {
            all = all.with_declarations([(point, records[0].id)].into());
        }
        Checker::new(&all).check(&records[1].id)
    };
    let new = |j, n| Term::app(con(point_t(), j), (0..n).map(|_| one()));
    let on = |j, n| matching(new(0, 2), point_t(), vec![(j, n, one())]);
    assert_eq!(check(new(0, 2), true), []);
    assert_eq!(check(on(0, 2), true), []);
    let name = Callee::Definition(point);
    let call = |n| Term::app(point_t(), (0..n).map(|_| one()));
    assert_eq!(check(call(2), true), []);
    assert_eq!(check(call(1), true), [], "a partial application");
    for (t, fault) in [
        (
            new(0, 3),
            Fault::TooMany {
                callee: name.clone(),
                takes: 2,
                given: 3,
            },
        ),
        (
            call(3),
            Fault::TooMany {
                callee: name.clone(),
                takes: 2,
                given: 3,
            },
        ),
        (new(1, 2), Fault::NoConstructor { index: 1, of: 1 }),
        (on(1, 2), Fault::NoConstructor { index: 1, of: 1 }),
        (
            on(0, 1),
            Fault::Fields {
                constructor: name,
                expected: 2,
                found: 1,
            },
        ),
    ] {
        assert_eq!(check(t.clone(), true), [fault]);
        assert_eq!(check(t, false), [], "a struct whose layout is not known");
    }
}

#[test]
fn erasure() {
    let used = |n: &str| vec![Fault::ErasedUsed(n.into())];
    // g({A::Type}, x::A) = <body>, with A = Var(1) and x = Var(0).
    let g = |body| {
        after_lib(Definition::method(
            pi0("A", Term::Type(0), Term::arrow(v(0), int())),
            Term::lam("A", Term::lam("x", body)),
        ))
    };
    assert_eq!(g(v(0)), []);
    assert_eq!(g(v(1)), used("A"), "the signature erases it");
    // To an erased parameter of a definition or a constructor.
    assert_eq!(g(Term::app(d(1), [v(1), v(0)])), []);
    assert_eq!(g(Term::app(con(d(0), 0), [v(1), v(0), v(0)])), []);
    // A type that is computed needs its arguments; one that is erased does not.
    let list = || Term::app(d(0), [v(1)]);
    assert_eq!(g(list()), used("A"));
    assert_eq!(g(Term::app(d(1), [list(), v(0)])), []);
    assert_eq!(g(Term::app(Term::app(d(1), [v(1)]), [v(0)])), []);
    // To one that computes, and to a function nothing is known of.
    assert_eq!(g(Term::app(d(1), [v(1), v(1)])), used("A"));
    assert_eq!(
        g(Term::app(Term::Nominal(builtin("==")), [v(1), v(0)])),
        used("A")
    );
    // Types, holes' types and annotations do not compute.
    assert_eq!(g(Term::hole(v(1))), []);
    assert_eq!(g(Term::lam_typed("y", v(1), v(0))), []);
    let keep = Term::Unsafe(Aspect::Memory, Box::new(v(1)));
    assert_eq!(g(keep), used("A"));
    // A field that the constructor erases.
    let field = |i| g(matching(v(0), d(0), vec![(0, 3, v(i))]));
    assert_eq!(field(0), []);
    assert_eq!(field(2), used("f0"));
    // `let` with an erased binder.
    let let0 = |value, body| {
        g(Term::Let {
            binder: Binder::erased("t"),
            ty: None,
            value: Box::new(value),
            body: Box::new(body),
        })
    };
    assert_eq!(let0(v(1), one()), []);
    assert_eq!(let0(one(), v(0)), used("t"));
    // A parameter that is a function with an erased parameter itself.
    let poly = || pi0("B", Term::Type(0), Term::arrow(v(0), int()));
    let h = after_lib(Definition::method(
        pi0(
            "A",
            Term::Type(0),
            Term::arrow(poly(), Term::arrow(v(1), int())),
        ),
        Term::lam(
            "A",
            Term::lam("f", Term::lam("x", Term::app(v(1), [v(2), v(0)]))),
        ),
    ));
    assert_eq!(h, []);
}

#[test]
fn usages_agree_with_the_signature() {
    let m = |declared, says| {
        let signature = Term::Pi {
            binder: with_usage("x", declared),
            domain: Box::new(int()),
            codomain: Box::new(int()),
        };
        faults(vec![Definition::method(
            signature,
            lam(with_usage("x", says), one()),
        )])
    };
    for declared in [Usage::Zero, Usage::One, Usage::Many] {
        for says in [Usage::Zero, Usage::One, Usage::Many] {
            let fine = says == declared || says == Usage::Many;
            let name = "x".to_string();
            let fault = Fault::Usage {
                name,
                says,
                declared,
            };
            let expected = if fine { vec![] } else { vec![fault] };
            assert_eq!(m(declared, says), expected);
        }
    }
}

#[test]
fn arity() {
    let too_many = |f: &[Fault], t, g| {
        assert!(
            matches!(f, [Fault::TooMany { takes, given, .. }] if (*takes, *given) == (t, g)),
            "{f:?}"
        );
    };
    let pair = |n| constant(Term::app(con(d(0), 0), (0..n).map(|_| one())));
    assert_eq!(pair(3), []);
    assert_eq!(pair(2), [], "a partial application");
    let f = pair(4);
    too_many(&f, 3, 4);
    assert!(matches!(&f[0], Fault::TooMany { callee: Callee::Constructor(c), .. } if c == "pair"));
    too_many(&constant(Term::app(d(0), [int(), int()])), 1, 2);
    let split = Term::app(Term::app(con(d(0), 0), [one(), one()]), [one(), one()]);
    too_many(&constant(split), 3, 4);
    // `id` may give back a function, which takes more.
    let f = Term::lam("x", v(0));
    let call = Term::app(d(1), [Term::arrow(int(), int()), f, one()]);
    assert_eq!(constant(call), []);
}

/// Terms far deeper than a thread's stack, and deep chains of calls.
#[test]
fn any_depth() {
    let n = 50_000;
    let run = move || {
        let (mut lams, mut calls, mut args) = (v(0), d(1), one());
        for _ in 0..n {
            lams = Term::lam("x", lams);
            calls = Term::app(calls, [one()]);
            args = Term::app(d(1), [int(), args]);
        }
        for t in [lams, calls, args] {
            assert_eq!(constant(t), []);
        }
    };
    let small = std::thread::Builder::new().stack_size(256 * 1024);
    small.spawn(run).unwrap().join().unwrap();
}

#[test]
fn many_faults_are_cut() {
    let t = Term::app(int(), (0..1000).map(v));
    let f = constant(t);
    assert_eq!(f.len(), sophialang_core::well_formed::MAX_FAULTS);
}

/// A fault's place leads to the term it is about, through calls of calls.
#[test]
fn a_fault_says_where_it_is() {
    let lit = || Term::Lit(Lit::Int64(1));
    let app = |h, args| Term::App(Box::new(h), args);
    // `1(1)(1, ?9)(?8)`, where `?n` is a variable nothing binds.
    let inner = app(app(lit(), vec![lit()]), vec![lit(), v(9)]);
    let def = Definition::constant(int(), app(inner, vec![v(8)]));
    let records = normalise_batch(std::slice::from_ref(&def), &mut Default::default()).unwrap();
    let all = Records::new(&records);
    let found = Checker::new(&all).check_at(&records[0].id);
    assert_eq!(found.len(), 2, "{found:?}");
    for f in found {
        let Fault::Unbound(i) = f.fault else {
            panic!("{f:?}");
        };
        assert_eq!(def.at(&f.at.unwrap()), Some(&v(i)));
    }
}

/// `under` raises what is free, below every kind of binder.
#[test]
fn a_term_stands_under_more_binders() {
    let term = |free: u32| {
        let b = || Binder::named("b");
        // Each has a bound variable, and the free one as seen from there.
        let both = |n: u32| Term::app(v(n - 1), [v(free + n)]);
        let let_ = Term::Let {
            binder: b(),
            ty: Some(Box::new(v(free))),
            value: Box::new(v(free)),
            body: Box::new(both(1)),
        };
        let match_ = Term::Match {
            scrutinee: Box::new(v(free)),
            data: Some(Box::new(v(free))),
            motive: Some(Box::new(v(free))),
            cases: vec![Case {
                constructor: 0,
                binders: vec![b(), b()],
                body: both(2),
            }],
        };
        let lam_ = Term::Lam {
            binder: b(),
            domain: Some(Box::new(v(free))),
            body: Box::new(both(1)),
        };
        let pi = Term::pi("b", v(free), both(1));
        Term::app(Term::hole(con(v(free), 0)), [let_, match_, lam_, pi])
    };
    assert_eq!(term(0).under(3), term(3));
    assert_eq!(term(2).under(0), term(2));
}

/// A struct with type parameters `(T::Type, {U::Type})` and fields `T`, `U`.
#[test]
fn a_struct_binds_its_type_parameters() {
    let id = |n: &str| sophialang_core::named_nominal("struct", n);
    let fields = |types: Vec<Term>| {
        let field = |(i, ty)| Field {
            name: format!("f{i}"),
            ty,
        };
        Body::Fields(types.into_iter().enumerate().map(field).collect())
    };
    let layout = |ty: Option<Term>, types: Vec<Term>| Definition {
        kind: Kind::Layout,
        ty,
        body: fields(types),
    };
    let list = |end: Term| Term::pi("T", Term::Type(0), pi0("U", Term::Type(0), end));
    let good = || layout(Some(list(Term::Type(0))), vec![v(1), v(1)]);
    let check = |def: Definition| {
        let records = normalise_batch(&[good(), def], &mut Default::default()).unwrap();
        let declared = [(id("Pair"), records[0].id)];
        let all = Records::new(&records).with_declarations(declared.into());
        Checker::new(&all).check(&records[1].id)
    };
    assert_eq!(check(good()), []);
    // One field reaches past the list; a list that ends in no universe.
    assert_ne!(check(layout(Some(list(Term::Type(0))), vec![v(2)])), []);
    assert_ne!(check(layout(None, vec![v(0)])), []);
    assert_eq!(check(layout(Some(list(int())), vec![])), [Fault::NoParent]);

    let pair = || Term::Nominal(id("Pair"));
    let of = |e: Term| Definition::constant(Term::app(pair(), [int(), int()]), e);
    let build = Term::Con {
        ty: Box::new(pair()),
        index: 0,
    };
    let full = Term::app(build.clone(), [int(), int(), one(), one()]);
    assert_eq!(check(of(full.clone())), []);
    assert_ne!(check(of(Term::app(full, [one()]))), [], "one too many");
    let take = |binders: Vec<Binder>, body: Term| {
        let case = Case {
            constructor: 0,
            binders,
            body,
        };
        let ty = Term::app(pair(), [int(), int()]);
        Definition::method(
            Term::arrow(ty.clone(), int()),
            lam(
                Binder::named("p"),
                Term::Match {
                    scrutinee: Box::new(v(0)),
                    data: Some(Box::new(ty)),
                    motive: None,
                    cases: vec![case],
                },
            ),
        )
    };
    let names = |n: usize| (0..n).map(|i| Binder::named(format!("b{i}"))).collect();
    assert_eq!(check(take(names(4), v(0))), []);
    assert_ne!(check(take(names(2), v(0))), [], "too few names");
    // `U` is erased, `T` is kept.
    assert_ne!(check(take(names(4), v(2))), []);
    assert_eq!(check(take(names(4), v(3))), []);
}

/// A parent is an abstract type, and no type is within itself.
#[test]
fn parents_are_abstract_and_make_no_circle() {
    let id = |n: &str| sophialang_core::named_nominal("abstract", n);
    let name = |n: &str| Term::Nominal(id(n));
    let below = |t: Term| Term::app(Term::Nominal(builtin("Below")), [t]);
    let abstract_ = |ty: Term| Definition {
        kind: Kind::Abstract,
        ty: Some(ty),
        body: Body::None,
    };
    let with = |body: Body, kind: Kind, parent: Term| Definition {
        kind,
        ty: Some(below(parent)),
        body,
    };
    let fields = || Body::Fields(Vec::new());
    // `Shape`, `Round <: Shape`, `Seq(A)`, and `Left <: Right <: Left`.
    let types = [
        ("Shape", abstract_(Term::Type(0))),
        ("Round", abstract_(below(name("Shape")))),
        ("Seq", abstract_(Term::arrow(Term::Type(0), Term::Type(0)))),
        ("Left", abstract_(below(name("Right")))),
        ("Right", abstract_(below(name("Left")))),
        ("Point", with(fields(), Kind::Layout, name("Shape"))),
    ];
    let check = |def: Definition| {
        let mut defs: Vec<Definition> = types.iter().map(|t| t.1.clone()).collect();
        defs.push(def);
        let records = normalise_batch(&defs, &mut Default::default()).unwrap();
        let declared = types.iter().zip(&records).map(|(t, r)| (id(t.0), r.id));
        let all = Records::new(&records).with_declarations(declared.collect());
        Checker::new(&all).check(&records.last().unwrap().id)
    };
    for kind in [Kind::Layout, Kind::Data, Kind::Abstract] {
        let def = |parent: Term| {
            let body = match kind {
                Kind::Layout => fields(),
                Kind::Data => Body::Constructors(Vec::new()),
                _ => Body::None,
            };
            with(body, kind, parent)
        };
        for parent in [
            name("Shape"),
            name("Round"),
            Term::Nominal(builtin("Real")),
            Term::app(name("Seq"), [int()]),
        ] {
            assert_eq!(check(def(parent.clone())), [], "{kind:?} {parent:?}");
        }
        for parent in [int(), name("Point"), Term::Type(0)] {
            assert_eq!(check(def(parent)), [Fault::NoParent], "{kind:?}");
        }
        assert_eq!(check(def(name("Left"))), [Fault::ParentCycle], "{kind:?}");
    }
}
