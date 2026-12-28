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

function add(a::Nat, b::Nat)::Nat
    match a :: Nat
        zero => b
        succ(k) => Nat.succ(add(k, b))
    end
end

const Row::Type{1} = Type
const Ints::Type = List(Int64)
const Step::Type = Int64 --> Int64

function Pick(b::Bool)::Type
    match b :: Bool
        false => Int64
        true => Nat
    end
end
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
        // Through the bodies of constants and functions.
        "const it::Ints = List.cons(Int64, 1, List.nil(Int64))",
        "const it::List(Int64) = id(Ints, List.nil(Int64))",
        "function it(xs::Ints)::Int64\n match xs :: List\n nil(_) => 0\n cons(_, x, r) => x\n end\nend",
        "const it::Int64 = (x -> x + 1)(2)",
        "function it(f::Step)::Int64\n f(1)\nend",
        "const it::Step = x -> x + 1",
        "const it::Pick(true) = one",
        "function it(x::Pick(false), y::Int64)::Bool\n x < y\nend",
        "const it::Row = List(Nat)",
        "const it::Vec(Int64, one) = Vec.more(Int64, Nat.zero, 4, Vec.empty(Int64))",
        "const it::Up(pred(one)) = Up.up(Nat.zero)",
        "const it::Up(add(one, one)) = Up.up(Nat.succ(one))",
        "function it(a::Nat, b::Nat)::Up(add(a, b))\n Up.up(add(a, b))\nend",
        "function it(a::Nat, b::Nat)::Up(add(Nat.succ(a), b))\n Up.up(Nat.succ(add(a, b)))\nend",
        "function on(n::Nat)::Nat\n on(n)\nend\nconst it::Up(on(one)) = Up.up(on(one))",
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
            "const it::Up(pred(one)) = Up.up(one)",
            "wrong: `Up.up(one)` has type `Up(one)`, where `Up(pred(one))` is expected",
        ),
        (
            "const it::Ints = List.nil(Nat)",
            "wrong: `List.nil(Nat)` has type `List(Nat)`, where `Ints` is expected",
        ),
        (
            "const it::Pick(false) = one",
            "wrong: `one` has type `Nat`, where `Pick(false)` is expected",
        ),
        (
            "data It :: Int64\n it :: Int64\nend",
            "wrong: the result of a `data` is no universe\nwrong: the constructor `it` gives another type",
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

/// An answer names the definitions whose body it rests on, and no other.
#[test]
fn bodies_read_are_named() {
    let read = |text: &str| {
        let p = program(&format!("{PRELUDE}\n{text}"));
        let (_, v) = p.verdicts().pop().unwrap();
        let name = |d| p.records.iter().position(|r| r.id == d);
        let mut names: Vec<&str> = v
            .unfolded
            .into_iter()
            .map(|d| p.names[name(d).unwrap()].as_str())
            .collect();
        names.sort();
        names.join(" ")
    };
    assert_eq!(read("const it::Nat = add(one, pred(one))"), "");
    assert_eq!(read("const it::Ints = List.nil(Int64)"), "Ints");
    assert_eq!(
        read("const it::Up(pred(one)) = Up.up(Nat.zero)"),
        "one pred"
    );
    // The same call: nothing to compute.
    assert_eq!(read("const it::Up(pred(one)) = Up.up(pred(one))"), "");
    // `same_call` fails on the arguments, so both are computed.
    assert_eq!(
        read("function it(a::Nat, b::Nat)::Up(add(a, b))\n Up.up(add(b, a))\nend"),
        "add"
    );
}

/// Never "typed" and never "wrong" by a guess.
#[test]
fn open() {
    for text in [
        "const it::Nat = ?(Nat)",
        "const it::Bool = Holder.hold(double) == Holder.hold(double)",
        "const it::Bool = Hidden.hide(Int64, 1) == Hidden.hide(Bool, true)",
        "const it::Bool = Option.some(Holder, Holder.hold(double)) == Option.none(Holder)",
        // The same number, but not by computing alone.
        "function it(a::Nat, b::Nat)::Up(add(a, b))\n Up.up(add(b, a))\nend",
        // It never ends.
        "function on(n::Nat)::Nat\n on(n)\nend\nconst it::Up(on(one)) = Up.up(one)",
        // The checker does not compute with numbers.
        "data At :: Int64 --> Type\n at :: (n::Int64) --> At(n)\nend\nconst it::At(1 + 1) = At.at(2)",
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

/// Structs with a list of type parameters (B-126). A bound stays open.
#[test]
fn type_parameters_of_structs() {
    const TYPES: &str = "
struct Pair(A::Type, B::Type)
    a::A
    b::B
end
struct Quiet({A::Type})
    held::List(A)
end
struct Tag(A::Type)
end
data Tree(A::Type)
    leaf :: Tree(A)
    node :: Tree(A) --> A --> Tree(A)
end
function first({A::Type}, {B::Type}, p::Pair(A, B))::A
    match p :: Pair
        Pair(_, _, a, _) => a
    end
end
";
    for (name, v) in program(&format!("{PRELUDE}\n{TYPES}")).verdicts() {
        assert!(v.is_typed(), "{name}: {v:?}");
    }
    let cases = [
        (
            "const c::Pair(Int64, Bool) = Pair(Int64, Bool, 1, true)",
            "typed",
        ),
        ("const c::Type = Pair(Int64, Bool)", "typed"),
        ("const c::Type --> Type --> Type = Pair", "typed"),
        ("const c::Type --> Type = Pair(Int64)", "typed"),
        (
            "const c::Bool --> Pair(Int64, Bool) = Pair(Int64, Bool, 1)",
            "typed",
        ),
        (
            "const c::Int64 = first(Int64, Bool, Pair(Int64, Bool, 1, true))",
            "typed",
        ),
        (
            "const c::Quiet(Int64) = Quiet(Int64, List.nil(Int64))",
            "typed",
        ),
        ("const c::Type = Tag(Int64)", "typed"),
        ("const c::Tag(Int64) = Tag(Int64)()", "typed"),
        (
            "const c::Tree(Int64) = Tree.node(Int64, Tree.leaf(Int64), 1)",
            "typed",
        ),
        (
            "const c::Pair(Int64, Bool) = Pair(Int64, Bool, true, 1)",
            "wrong: `true` has type `Bool`, where `Int64` is expected\nwrong: `1` has type `Int64`, where `Bool` is expected",
        ),
        (
            "const c::Quiet(Bool) = Quiet(Int64, List.nil(Int64))",
            "wrong: `Quiet(Int64, List.nil(Int64))` has type `Quiet(Int64)`, where `Quiet(Bool)` is expected",
        ),
        (
            "const c::Tag(Bool) = Tag(Int64)()",
            "wrong: `Tag(Int64)()` has type `Tag(Int64)`, where `Tag(Bool)` is expected",
        ),
        (
            "function f(p::Pair(Int64, Bool))::Bool\n match p :: Pair\n Pair(_, _, a, _) => a\n end\nend",
            "wrong: `a` has type `Int64`, where `Bool` is expected",
        ),
        (
            "struct Bad(n::Int64)\n a::n\nend",
            "wrong: `n` is used as a type, and has type `Int64`",
        ),
    ];
    all(&cases
        .map(|(text, says)| (format!("{TYPES}\n{text}"), says))
        .iter()
        .map(|(t, s)| (t.as_str(), *s))
        .collect::<Vec<_>>());
}

/// The rule that a value of `Real` may be an `Int64` is not built (B-115).
/// Until then the checker calls nothing about abstract types wrong.
#[test]
fn abstract_types_are_left_open() {
    use sophialang_core::samples::builtin;
    use sophialang_core::{Body, Definition, Kind, Lit, Records, Term, named_nominal};

    let id = |n: &str| named_nominal("x", n);
    let named = |n: &str| Term::Nominal(id(n));
    let real = || Term::Nominal(builtin("Real"));
    let below = |t: Term| Term::app(Term::Nominal(builtin("Below")), [t]);
    let of = |kind, ty, body| Definition { kind, ty, body };
    let one = || Term::Lit(Lit::Int64(1));
    let point = || Term::Con {
        ty: Box::new(named("Point")),
        index: 0,
    };
    let bounded = Term::pi("A", below(real()), Term::arrow(Term::Var(0), Term::Var(1)));
    let defs = [
        of(Kind::Abstract, Some(below(real())), Body::None),
        of(
            Kind::Layout,
            Some(below(named("Shape"))),
            Body::Fields(Vec::new()),
        ),
        of(
            Kind::Data,
            Some(below(named("Shape"))),
            Body::Constructors(Vec::new()),
        ),
        Definition::constant(real(), one()),
        Definition::constant(named("Shape"), point()),
        of(Kind::Postulate, Some(bounded), Body::None),
        // Two types that are what they are.
        Definition::constant(named("Point"), one()),
    ];
    let records = sophialang_core::normalise_batch(&defs, &mut Default::default()).unwrap();
    let declared = [(id("Shape"), records[0].id), (id("Point"), records[1].id)];
    let defs = Records::new(&records).with_declarations(declared.into());
    let checker = sophialang_check::Checker {
        defs: &defs,
        prims: &Default::default(),
        names: &|d| d.short(8),
        steps: sophialang_check::STEPS,
    };
    let wrong = records
        .iter()
        .map(|r| !checker.check(&r.id).wrong.is_empty());
    let wrong: Vec<bool> = wrong.collect();
    assert_eq!(wrong, [false, false, false, false, false, false, true]);
}

/// `[a, b]`, `T[a]`, `v[i]` and `length` (Design/Array Values).
#[test]
fn vectors() {
    all(&[
        ("const c::Vector(Int64) = [1, 2]", "typed"),
        ("const c::Vector(Vector(Float64)) = [[1.0], [2.0]]", "typed"),
        ("const c::Vector(Any) = []", "typed"),
        ("const c::Vector(Float64) = Float64[]", "typed"),
        ("const c::Vector(Any) = Any[1, 2.0]", "typed"),
        (
            "const c::Vector(List(Int64)) = List(Int64)[List.nil(Int64)]",
            "typed",
        ),
        (
            "function f({A::Type}, x::A)::Vector(A)\n    [x, x]\nend",
            "typed",
        ),
        (
            "function f(A::Type, x::A)::Vector(A)\n    A[x]\nend",
            "typed",
        ),
        (
            "function f(v::Vector(Float64))::Int64\n    length(v)\nend",
            "typed",
        ),
        ("const c::Bool = [1] == [1]", "typed"),
        (
            "const c::Int64 = [1, 2]",
            "wrong: `vect(1, 2)` has type `Vector(Int64)`, where `Int64` is expected",
        ),
        (
            "const c::Vector(Int64) = [1, 2.0]",
            "wrong: a vector of `Int64` and `Float64`",
        ),
        (
            "const c::Vector(Float64) = Float64[1]",
            "wrong: `1` has type `Int64`, where `Float64` is expected",
        ),
        (
            "function f(v::Vector(Float64))::Float64\n    v[1]\nend",
            "wrong: an array is indexed by an `Index`, not by `Int64`",
        ),
        (
            "const c::Int64 = length(\"a\")",
            "open: `length` needs dispatch (B-131)",
        ),
        (
            "const c::Vector(List(Int64)) = [List.nil(Int64)]",
            "open: whether it is one type: a vector of `List(Int64)` and `List(Int64)`",
        ),
    ]);
}

/// `v[i]` gives the element type, for the `Index` that the program knows.
#[test]
fn an_element_has_the_type_of_the_vector() {
    let index = "data Index :: Type\n    offset :: Int64 --> Index\nend";
    let answer = says(&format!(
        "{index}\nfunction f(v::Vector(Float64), i::Index)::Float64\n    v[i]\nend"
    ));
    assert_eq!(answer, "typed");
    let answer = says(&format!(
        "{index}\nfunction f(v::Vector(Float64), i::Index)::Int64\n    v[i]\nend"
    ));
    assert!(answer.starts_with("wrong:"), "{answer}");
}

/// A signature may name `Vector(A)` (Design/Array Values).
#[test]
fn vector_is_a_type_of_types() {
    all(&[
        (
            "function f(v::Vector(Float64))::Vector(Float64)\n    v\nend",
            "typed",
        ),
        (
            "function f({A::Type}, v::Vector(Vector(A)))::Vector(Vector(A))\n    v\nend",
            "typed",
        ),
        (
            "const c::Vector(1) = c",
            "wrong: `1` has type `Int64`, where `Type` is expected",
        ),
    ]);
}

/// `reshape`, `size`, `length`, `m[i, j]` and `==` (Design/Array Values).
#[test]
fn matrices() {
    let one = "reshape([1.0, 2.0], 1, 2)";
    let index = "data Index :: Type\n    offset :: Int64 --> Index\nend";
    let m = "m::Matrix(Float64), i::Index, k::Int64";
    let cases = [
        ("Matrix(Float64)", one, "typed"),
        ("Matrix(Any)", "reshape([], 0, 0)", "typed"),
        ("Vector(Matrix(Float64))", "[m, m]", "typed"),
        ("Int64", "size(m, 1) + size(m, k)", "typed"),
        ("Int64", "length(m)", "typed"),
        ("Float64", "m[i, i]", "typed"),
        ("Bool", "m == m", "typed"),
        (
            "Int64",
            "m[i, i]",
            "wrong: `getindex(m, i, i)` has type `Float64`",
        ),
        (
            "Float64",
            "size(m, 1)",
            "wrong: `size(m, 1)` has type `Int64`",
        ),
        ("Matrix(Int64)", one, "wrong: `reshape("),
        (
            "Vector(Float64)",
            "m",
            "wrong: `m` has type `Matrix(Float64)`",
        ),
        (
            "Float64",
            "m[i, 1]",
            "wrong: an array is indexed by an `Index`, not by `Int64`",
        ),
        (
            "Float64",
            "m[k, i]",
            "wrong: an array is indexed by an `Index`, not by `Int64`",
        ),
        (
            "Bool",
            "m == [1.0]",
            "wrong: `==` on `Matrix(Float64)` and `Vector(Float64)`",
        ),
        // The run gives these to a method.
        ("Float64", "m[i]", "open: `getindex` needs dispatch (B-131)"),
        (
            "Float64",
            "[1.0][i, i]",
            "open: `getindex` needs dispatch (B-131)",
        ),
        (
            "Float64",
            "m[1, true]",
            "open: `getindex` needs dispatch (B-131)",
        ),
        (
            "Int64",
            "size([1.0], 1)",
            "open: `size` needs dispatch (B-131)",
        ),
        ("Int64", "size(m, i)", "open: `size` needs dispatch (B-131)"),
        (
            "Any",
            "reshape(m, 1, 1)",
            "open: `reshape` needs dispatch (B-131)",
        ),
        (
            "Any",
            "reshape([1.0], 1, i)",
            "open: `reshape` needs dispatch (B-131)",
        ),
    ];
    for (ty, body, expected) in cases {
        let answer = says(&format!("{index}\nfunction f({m})::{ty}\n    {body}\nend"));
        assert!(answer.starts_with(expected), "{body}: {answer}");
    }
    // One mistake, one message.
    for body in [
        "size(nope, 1)",
        "length(nope)",
        "reshape(nope, 1, 1)",
        "m[i, nope]",
    ] {
        let answer = says(&format!("{index}\nfunction f({m})::Any\n    {body}\nend"));
        assert_eq!(answer, "open: `nope` is not defined", "{body}");
    }
    all(&[(
        "const c::Matrix(1) = c",
        "wrong: `1` has type `Int64`, where `Type` is expected",
    )]);
}
