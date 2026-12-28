//! `[a, b]`, `v[i]` and `T[a]`: what they are and that they print back.

use sophialang_core::samples::builtin;
use sophialang_core::{Checker, Definition, Fault, Records, Term, normalise_batch, normalise_one};
use sophialang_syntax::{EmptyEnv, Limits, Profile, ToPrint, parse_text, print_checked};

fn read(text: &str) -> Result<Definition, String> {
    parse_text(&EmptyEnv, "", text, Limits::default())
        .map(|(items, _)| items[0].definition().clone())
        .map_err(|d| d[0].message.clone())
}

/// The call that the brackets of `const c::Any = …` stand for.
fn call(expr: &str) -> (String, usize) {
    let def = read(&format!("const c::Any = {expr}")).unwrap();
    let sophialang_core::Body::Term(Term::App(head, args)) = &def.body else {
        panic!("{expr} is no call");
    };
    let name = ["vect", "getindex"]
        .into_iter()
        .find(|n| **head == Term::Nominal(builtin(n)));
    (name.unwrap_or("?").to_string(), args.len())
}

#[test]
fn brackets_are_calls_of_built_ins() {
    assert_eq!(call("[]"), ("vect".into(), 0));
    assert_eq!(call("[1, 2]"), ("vect".into(), 2));
    assert_eq!(call("[\n    1,\n    2,\n]"), ("vect".into(), 2));
    assert_eq!(call("Float64[]"), ("getindex".into(), 1));
    assert_eq!(call("Float64[1.0]"), ("getindex".into(), 2));
    assert_eq!(call("[1][2]"), ("getindex".into(), 2));
    // The same term as the call written out.
    assert_eq!(
        read("const c::Any = [1][2]"),
        read("const c::Any = getindex(vect(1), 2)")
    );
    // As in Julia, a `[` that does not touch is not an index.
    assert!(read("const c::Any = x [1]").is_err());
    assert!(read("const c::Any = [1 2]").is_err());
}

#[test]
fn a_namespace_cannot_take_the_brackets_over() {
    let text = "const getindex::Int64 = 1\n\nconst c::Any = [1][1]\n";
    let (items, _) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
    let sophialang_core::Body::Term(Term::App(head, _)) = &items[1].definition().body else {
        panic!("no call");
    };
    assert_eq!(**head, Term::Nominal(builtin("getindex")));
}

/// `T[x]` computes `T`, so an erased `T` is a fault (SPEC-003 §7).
#[test]
fn the_element_type_cannot_be_erased() {
    let faults = |params: &str| {
        let text = format!("function f({params}, x::T)::Any\n    T[x]\nend\n");
        let def = read(&text).unwrap();
        let records = normalise_batch(&[def], &mut Default::default()).unwrap();
        Checker::new(&Records::new(&records)).check(&records[0].id)
    };
    assert_eq!(faults("T::Type"), []);
    assert!(matches!(faults("{T::Type}")[..], [Fault::ErasedUsed(_)]));
}

#[test]
fn brackets_print_back() {
    for expr in [
        "[]",
        "[1.0, 2.0]",
        "[[1], [2]][x]",
        "Float64[]",
        "Vector(Float64)[[1.0]]",
        "f(x)[1](2)[3]",
        "(a + b)[i]",
        "a + v[i] * 2",
        "(y -> y)[1]",
        "(-1)[1]",
        "v[i, x]",
        "reshape([1.0, 2.0], 1, 2)[i, i]",
        "Matrix(Float64)[size(v, 1)]",
    ] {
        let text = format!("const c::Any = a -> b -> f -> i -> v -> x -> {expr}");
        let def = read(&text).unwrap();
        let record = normalise_one(&def).unwrap();
        let item = ToPrint {
            name: "c",
            def: &def,
            id: Some(record.id),
            index: 0,
            nominal: false,
        };
        for profile in ["julia", "rust"] {
            let profile = Profile::built_in(profile).unwrap();
            let out = print_checked(&EmptyEnv, "", &profile, std::slice::from_ref(&item));
            assert!(out.mismatch.is_none(), "{expr}: {:?}", out.mismatch);
            assert!(out.text.contains(expr), "{expr} printed as {}", out.text);
        }
    }
}
