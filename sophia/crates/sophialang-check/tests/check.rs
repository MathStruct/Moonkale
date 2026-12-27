//! What is typed, what is wrong and what is left open, on written programs.

mod common;

use common::program;

const PRELUDE: &str = "
data Nat :: Type
    zero :: Nat
    succ :: Nat --> Nat
end

data Option :: Type --> Type
    none :: {A::Type} --> Option(A)
    some :: {A::Type} --> A --> Option(A)
end

data List :: Type --> Type
    nil :: {A::Type} --> List(A)
    cons :: {A::Type} --> A --> List(A) --> List(A)
end

data Vec :: Type --> Nat --> Type
    empty :: {A::Type} --> Vec(A, Nat.zero)
    more :: {A::Type} --> (n::Nat) --> A --> Vec(A, n) --> Vec(A, Nat.succ(n))
end

data Holder :: Type
    hold :: (Int64 --> Int64) --> Holder
end

data Hidden :: Type
    hide :: {B::Type} --> B --> Hidden
end

data Up :: Nat --> Type
    up :: (n::Nat) --> Up(n)
end

function double(x::Int64)::Int64
    x + x
end

function id({A::Type}, x::A)::A
    x
end

function pred(n::Nat)::Nat
    match n :: Nat
        zero => Nat.zero
        succ(k) => k
    end
end

const one::Nat = Nat.succ(Nat.zero)
";

/// The answer for the last definition, as text.
fn says(text: &str) -> String {
    let p = program(&format!("{PRELUDE}\n{text}"));
    let (_, v) = p.verdicts().pop().unwrap();
    let line = |s: &str, p: &sophialang_check::Problem| format!("{s}: {}", p.message);
    let mut all: Vec<String> = v.wrong.iter().map(|p| line("wrong", p)).collect();
    all.extend(v.undecided.iter().map(|p| line("open", p)));
    match v.is_typed() {
        true => "typed".into(),
        false => all.join("\n"),
    }
}

#[track_caller]
fn all(cases: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (text, expected) in cases {
        let found = says(text);
        if found != *expected {
            bad.push(format!("{text}\n  expected {expected}\n  found    {found}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}

#[test]
fn the_prelude_is_typed() {
    for (name, v) in program(PRELUDE).verdicts() {
        assert!(v.is_typed(), "{name}: {v:?}");
    }
}

#[test]
fn typed() {
    let texts = [
        "const it::Int64 = double(3)",
        "const it::Nat = id(Nat, one)",
        "const it::Type = List(Nat)",
        "const it::Option(Int64) = Option.some(Int64, 3)",
        "function it(f::Int64 --> Nat, x::Int64)::Nat\n f(x)\nend",
        "function it({A::Type}, x::Option(A), d::A)::A\n match x :: Option\n none(_) => d\n some(_, v) => v\n end\nend",
        "function it({A::Type}, xs::List(A), ys::List(A))::List(A)\n match xs :: List\n nil(_) => ys\n cons(_, x, r) => List.cons(A, x, it(A, r, ys))\n end\nend",
        "const it::Bool = match (1 < 2) :: Bool\n false => true\n true => false\n end",
        "const it::Float64 = 1 / 2",
        "const it::Bool = 'a' < 'b'",
        "const it::Bool = one == Nat.zero",
        "const it::Bool = Option.some(Nat, one) == Option.none(Nat)",
        "const it::Int64 = let x = 2\n x + x\n end",
        "const it::Vec(Int64, Nat.zero) = Vec.empty(Int64)",
        "const it::Vec(Int64, Nat.succ(Nat.zero)) = Vec.more(Int64, Nat.zero, 4, Vec.empty(Int64))",
        "test it = double(2) == 4",
        "postulate it :: Nat --> Prop",
    ];
    let cases: Vec<_> = texts.iter().map(|t| (*t, "typed")).collect();
    all(&cases);
}

#[test]
fn wrong() {
    all(&[
        (
            "const it::Int64 = double(true)",
            "wrong: `true` has type `Bool`, where `Int64` is expected",
        ),
        (
            "const it::Nat = double(1)",
            "wrong: `double(1)` has type `Int64`, where `Nat` is expected",
        ),
        (
            "const it::Int64 = double(1, 2)",
            "wrong: the argument 2 is given to a value of type `Int64`",
        ),
        (
            "const it::Int64 = double",
            "wrong: `double` has type `(x::Int64) --> Int64`, where `Int64` is expected",
        ),
        (
            "const it::Int64 = id(Nat, 3)",
            "wrong: `3` has type `Int64`, where `Nat` is expected\n\
             wrong: `id(Nat, 3)` has type `Nat`, where `Int64` is expected",
        ),
        (
            "function it(n::Nat)::Nat\n match n :: Nat\n succ(k) => k\n end\nend",
            "wrong: the `match` has no case for `zero`",
        ),
        (
            "function it(n::Nat)::Nat\n match n :: Nat\n zero => 1\n succ(k) => k\n end\nend",
            "wrong: `1` has type `Int64`, where `Nat` is expected",
        ),
        (
            "function it(n::Int64)::Nat\n match n :: Nat\n zero => one\n succ(k) => k\n end\nend",
            "wrong: a `match` on a value of type `Int64`",
        ),
        (
            "const it::Bool = 1 == 1.0",
            "wrong: `==` on `Int64` and `Float64`",
        ),
        (
            "const it::Bool = true + true",
            "wrong: `+` on `Bool` and `Bool`",
        ),
        (
            "const it::Option(Nat) = Option.some(Int64, 3)",
            "wrong: `Option.some(Int64, 3)` has type `Option(Int64)`, where `Option(Nat)` is expected",
        ),
        (
            "function it(x::one)::Nat\n one\nend",
            "wrong: `one` is used as a type, and has type `Nat`",
        ),
        (
            "function it({A::Type}, {B::Type}, x::A)::B\n x\nend",
            "wrong: `x` has type `A`, where `B` is expected",
        ),
        (
            "const it::Type = Type",
            "wrong: `Type` has type `Type{1}`, where `Type` is expected",
        ),
        (
            "test it = 3",
            "wrong: `3` has type `Int64`, where `Bool` is expected",
        ),
        (
            "data It :: Type\n it :: Nat --> Nat\nend",
            "wrong: the constructor `it` gives another type",
        ),
    ]);
}

/// A place leads to the term that the message is about.
#[test]
fn places_are_those_of_the_definition() {
    use sophialang_core::{Place, Term, definition_of};
    let p = program(&format!(
        "{PRELUDE}\nfunction it(n::Nat, b::Bool)::Int64\n match n :: Nat\n zero => 1 + 2\n succ(k) => let y = 7\n double(b)\n end\n end\nend"
    ));
    let (_, v) = p.verdicts().pop().unwrap();
    assert_eq!(v.wrong.len(), 1, "{v:?}");
    let place = &v.wrong[0].place;
    // In the second term, the body: under the two parameters, the second
    // case (after the matched value and its type), the body of the `let`,
    // the argument.
    let down = Place {
        part: 1,
        path: vec![0, 0, 3, 1, 1],
    };
    assert_eq!(*place, down);
    let def = definition_of(p.records.last().unwrap()).unwrap();
    assert_eq!(def.at(place), Some(&Term::Var(2)));
    assert_eq!(def.at(&Place { part: 2, ..down }), None);
}

/// Never "typed" and never "wrong" by a guess.
#[test]
fn open() {
    for text in [
        "const it::Nat = ?(Nat)",
        "const it::Bool = Holder.hold(double) == Holder.hold(double)",
        "const it::Bool = Hidden.hide(Int64, 1) == Hidden.hide(Bool, true)",
        "const it::Bool = Option.some(Holder, Holder.hold(double)) == Option.none(Holder)",
        // Needs the value of `one`, or of `pred(one)`.
        "const it::Vec(Int64, one) = Vec.more(Int64, Nat.zero, 4, Vec.empty(Int64))",
        "const it::Up(pred(one)) = Up.up(Nat.zero)",
        "const it::Up(Nat.zero) = Up.up(pred(one))",
        // Its cases refine the type.
        "function it(n::Nat, v::Vec(Int64, n))::Int64\n match v :: Vec\n empty(_) => 0\n more(_, m, x, r) => x\n end\nend",
        "function it(n::Nat)::Up(n)\n match n :: Nat\n zero => Up.up(Nat.zero)\n succ(k) => Up.up(Nat.succ(k))\n end\nend",
        "function it(x::Any)::Int64\n x\nend",
        "const it::Int64 = length(\"abc\")",
    ] {
        let found = says(text);
        assert!(
            found.starts_with("open: ") && !found.contains("wrong: "),
            "{text}\n{found}"
        );
    }
}

/// A deep term, a deep type and a type that doubles by substitution: no
/// overflow, an answer in bounded time, a message of bounded size.
#[test]
fn bounded() {
    use sophialang_core::samples::builtin;
    use sophialang_core::{Body, Definition, Kind, Records, Term, normalise_batch};
    let int = || Term::Nominal(builtin("Int64"));
    let check = |ty: Term, body: Term| {
        let def = Definition {
            kind: Kind::Constant,
            ty: Some(ty),
            body: Body::Term(body),
        };
        let r = normalise_batch(&[def], &mut Default::default()).unwrap();
        let checker = sophialang_check::Checker {
            defs: &Records::new(&r),
            prims: &Default::default(),
            names: &|d| d.short(8),
            steps: sophialang_check::STEPS,
        };
        checker.check(&r[0].id)
    };
    let small = std::thread::Builder::new().stack_size(512 << 10);
    let run = move || {
        let one = || Term::Lit(sophialang_core::Lit::Int64(1));
        let plus = |a, b| Term::App(Box::new(Term::Nominal(builtin("+"))), vec![a, b]);
        let deep = (0..2000).fold(one(), |t, _| plus(t, one()));
        assert!(check(int(), deep).is_typed());
        let arrows = (0..2000).fold(int(), |t, _| Term::arrow(int(), t));
        let v = check(int(), Term::hole(arrows));
        assert!(v.wrong[0].message.len() < 1000, "{v:?}");
        // let T1 = T0 --> T0; let T2 = T1 --> T1; … twice, then compared.
        let double = |bottom: Term, n: u32| {
            (0..n).fold(bottom, |t, _| {
                let twice = Term::arrow(Term::Var(0), Term::Var(1));
                Term::App(
                    Box::new(Term::Lam {
                        binder: sophialang_core::Binder::named("T"),
                        domain: Some(Box::new(Term::Type(0))),
                        body: Box::new(twice),
                    }),
                    vec![t],
                )
            })
        };
        let bool = Term::Nominal(builtin("Bool"));
        let v = check(double(int(), 60), Term::hole(double(bool, 60)));
        assert!(!v.is_typed());
        let all = v.wrong.iter().chain(&v.undecided);
        assert!(all.clone().all(|p| p.message.len() < 2000), "{v:?}");
    };
    small.spawn(run).unwrap().join().unwrap();
}
