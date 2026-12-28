//! Calls of generic functions, on tables made by hand. The text has no
//! `generic` and `method` yet: here a function `area__1` is a method of `area`.

use std::collections::{BTreeSet, HashMap};

use proptest::prelude::*;
use sophia_hash::{Digest, NominalId, Record};
use sophialang_core::methods::Ty;
use sophialang_core::samples::{builtin, sample_nominal};
use sophialang_core::{Definition, Term, normalise_batch};
use sophialang_eval::{EvalError, Limits, NoMethods, Records, Run, Trace, World, eval_in, test_in};
use sophialang_syntax::{Env, Found, parse_text};

const TYPES: &str = "
data Nat :: Type
    zero :: Nat
    succ :: Nat --> Nat
end

data List :: Type --> Type
    nil :: {A::Type} --> List(A)
    cons :: {A::Type} --> A --> List(A) --> List(A)
end

data Array :: Type --> Type
    empty :: (A::Type) --> Array(A)
    push :: (A::Type) --> A --> Array(A) --> Array(A)
end

struct Circle
    r::Float64
end

struct Square
    side::Float64
end

struct Unit
end

const Number::Type = Float64
";

/// Names no definition has, that are generic functions.
struct Generics(BTreeSet<String>);

impl Env for Generics {
    fn lookup(&self, path: &str) -> Option<Found> {
        self.0.contains(path).then(|| Found::Nominal(id_of(path)))
    }
    fn constructors(&self, _: &Digest) -> Option<Vec<String>> {
        None
    }
    fn names_of(&self, _: &Digest) -> Vec<String> {
        Vec::new()
    }
}

fn id_of(name: &str) -> NominalId {
    match name {
        "plus" => builtin("+"),
        "same" => builtin("=="),
        "getindex" => builtin("getindex"),
        _ => sample_nominal(name),
    }
}

struct Program {
    records: Records,
    ids: HashMap<String, Digest>,
    world: HashMap<NominalId, Vec<Digest>>,
}

fn program(text: &str) -> Program {
    let generic = |l: &str| {
        let name = l.strip_prefix("function ")?.split('(').next()?;
        Some(name.split_once("__")?.0.to_string())
    };
    let mut generics: BTreeSet<String> = text.lines().filter_map(generic).collect();
    generics.insert("empty".into());
    // `# Circle <: Round` in a text gives a struct of `TYPES` a parent.
    let mut types = TYPES.to_string();
    for l in text.lines().filter_map(|l| l.strip_prefix("# ")) {
        let name = l.split(' ').next().unwrap();
        types = types.replace(&format!("struct {name}\n"), &format!("struct {l}\n"));
    }
    let text = format!("{types}\n{text}");
    let env = Generics(generics.clone());
    let (items, _) =
        parse_text(&env, "", &text, Default::default()).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    let defs: Vec<Definition> = items
        .iter()
        .map(|i| {
            i.definition().clone().map_terms(&mut |t| match t {
                Term::Draft(k) => {
                    let named = &items[k as usize];
                    match named.nominal_kind() {
                        Some(_) => Term::Nominal(sample_nominal(named.name())),
                        None => Term::Draft(k),
                    }
                }
                t => t,
            })
        })
        .collect();
    let records: Vec<Record> = normalise_batch(&defs, &mut Default::default()).unwrap();
    let mut ids = HashMap::new();
    let mut names: HashMap<_, _> = generics.iter().map(|g| (id_of(g), g.clone())).collect();
    let mut declared = HashMap::new();
    let mut world: HashMap<NominalId, Vec<Digest>> =
        generics.iter().map(|g| (id_of(g), Vec::new())).collect();
    for (i, r) in items.iter().zip(&records) {
        if i.nominal_kind().is_some() {
            declared.insert(sample_nominal(i.name()), r.id);
            names.insert(sample_nominal(i.name()), format!("geo.{}", i.name()));
        }
        if let Some((g, _)) = i.name().split_once("__") {
            world.get_mut(&id_of(g)).unwrap().push(r.id);
        }
        ids.insert(i.name().to_string(), r.id);
        names.insert(r.id, i.name().to_string());
    }
    Program {
        records: Records::new(&records)
            .with_declarations(declared)
            .with_names(names),
        ids,
        world,
    }
}

impl Program {
    fn traced(&self, world: &dyn World) -> (Result<Run, EvalError>, Trace) {
        let (r, t) = eval_in(&self.records, world, &self.ids["it"], Limits::default());
        (r.map_err(|f| f.error), t)
    }

    fn it(&self) -> Result<String, EvalError> {
        self.traced(&self.world).0.map(|r| r.text)
    }
}

/// The value of `e` with the methods in `text`.
fn it(text: &str, e: &str) -> Result<String, EvalError> {
    program(&format!("{text}\nconst it::Any = {e}\n")).it()
}

fn value(text: &str, e: &str) -> String {
    it(text, e).unwrap_or_else(|err| panic!("{e}: {err}"))
}

const AREA: &str = "
function area__1(c::Circle)::Float64
    match c :: Circle
        Circle(r) => 3.0 * r * r
    end
end
function area__2(s::Square)::Float64
    match s :: Square
        Square(a) => a * a
    end
end
function total(c::Circle, s::Square)::Float64
    area(c) + area(s)
end
";

const KINDS: &str = "
function kind__1(x::Any)::Int64
    0
end
function kind__2(x::Int64)::Int64
    1
end
function kind__3({A::Type}, xs::List(A))::Int64
    2
end
function kind__4(x::Number)::Int64
    3
end
function kind__5(x::Any, y::Nat)::Int64
    4
end
function kind__6(A::Type)::Int64
    5
end
function kind__7()::Int64
    6
end
function kind__8(u::Unit)::Int64
    7
end
";

#[test]
fn a_call_runs_the_method_for_its_arguments() {
    assert_eq!(value(AREA, "total(Circle(1.0), Square(2.0))"), "7.0");
    assert_eq!(value(AREA, "Circle(1.0)"), "Circle(1.0)");
    assert_eq!(value(AREA, "Circle(1.0) == Circle(1.0)"), "true");
    for (call, v) in [
        ("kind(3)", "1"),
        ("kind(true)", "0"),
        ("kind(2.5)", "3"),
        ("kind(Int64, List.nil(Int64))", "2"),
        ("kind(3, Nat.zero)", "4"),
        ("kind(List(Nat))", "5"),
        ("kind(Circle)", "5"),
        ("kind(Circle(1.0))", "0"),
        ("kind(Nat.succ)", "0"),
        ("kind(kind)", "0"),
        ("kind()", "6"),
        ("kind(Unit())", "7"),
        ("kind(Unit)", "5"),
        // Arguments run first, and from left to right.
        ("kind(kind(kind(true)))", "1"),
    ] {
        assert_eq!(value(KINDS, call), v, "{call}");
    }
}

#[test]
fn a_generic_function_is_a_value() {
    let text = "
function twice(f::Any --> Any, x::Any)::Any
    f(f(x))
end
function next__1(n::Int64)::Int64
    n + 1
end
function next__2(n::Nat)::Nat
    Nat.succ(n)
end
function pick__1(n::Int64)::Any
    next
end
function also__1(n::Int64)::Any
    twice(next, n)
end
";
    assert_eq!(value(text, "twice(next, 3)"), "5");
    assert_eq!(value(text, "twice(next, Nat.zero)"), "succ(succ(zero))");
    assert_eq!(value(text, "pick(0)(7)"), "8");
    assert_eq!(value(text, "also(1)"), "3");
}

/// A method may be another function, and a type parameter can be passed on.
#[test]
fn erased_types_pass_through() {
    let text = "
function size__1({A::Type}, xs::List(A))::Int64
    match xs :: List
        nil(_) => 0
        cons(T, x, r) => 1 + size(T, r)
    end
end
function both({A::Type}, xs::List(A), ys::List(A))::Int64
    size(A, xs) + size(A, ys)
end
";
    let xs = "List.cons(Int64, 1, List.cons(Int64, 2, List.nil(Int64)))";
    assert_eq!(value(text, &format!("both(Int64, {xs}, {xs})")), "4");
}

#[test]
fn what_cannot_run_says_why() {
    let gone = |e: &str| matches!(it(AREA, e), Err(EvalError::NoMethod { .. }));
    assert!(gone("area(3)"));
    assert!(gone("area(Circle(1.0), Circle(1.0))"));
    assert!(gone("empty(1)"));
    let e = it(AREA, "area(3)").unwrap_err();
    assert_eq!(e.to_string(), "no method for `area`(3)");
    assert!(!e.is_settled(), "another world may have a method");

    let two = "
function f__1(x::Any, y::Int64)::Int64
    1
end
function f__2(x::Int64, y::Any)::Int64
    2
end
";
    let e = it(two, "f(1, 2)").unwrap_err();
    assert!(
        matches!(e, EvalError::Ambiguous { methods: 2, .. }),
        "{e:?}"
    );
    assert_eq!(value(two, "f(1, true)"), "2");
    let three = format!("{two}function f__3(x::Int64, y::Int64)::Int64\n    3\nend\n");
    assert_eq!(value(&three, "f(1, 2)"), "3", "the meet decides");
}

/// SP-016: a method that asks for what a run cannot see stops the call, also
/// when another method would take it.
#[test]
fn a_method_that_asks_too_much_is_never_chosen() {
    for params in [
        "x::List(Int64)",
        "x::List(List(Int64))",
        "x::Int64 --> Int64",
    ] {
        let text = format!(
            "function f__1({params})::Int64\n    1\nend\nfunction f__2(x::Any)::Int64\n    2\nend\n"
        );
        for arg in ["List.nil(Int64)", "List.nil(Float64)", "Nat.succ"] {
            let r = it(&text, &format!("f({arg})"));
            assert!(
                matches!(r, Err(EvalError::Unseen { .. })),
                "{params} {arg} {r:?}"
            );
        }
    }
}

/// An argument that does not say what a method asks for stops the call: here
/// `A` is erased before the array is made, which the build refuses.
#[test]
fn a_type_that_is_lost_on_the_way() {
    let text = "
function lost({A::Type})::Any
    Array.empty(List(A))
end
function f__1(x::Array(List(Int64)))::Int64
    1
end
function f__2(x::Any)::Int64
    2
end
function g__1({A::Type}, x::Array(A))::Int64
    1
end
function g__2({A::Type}, x::A, y::A)::Int64
    1
end
function g__3({A::Type}, x::Any, y::Any)::Int64
    2
end
";
    assert_eq!(value(text, "f(Array.empty(List(Int64)))"), "1");
    assert_eq!(value(text, "f(Array.empty(Int64))"), "2");
    let e = it(text, "f(lost(Int64))").unwrap_err();
    let said = e.to_string();
    assert!(
        said.ends_with("names a type that an argument does not say"),
        "{said}"
    );
    assert!(said.starts_with("`f`(empty(List(_))) may need"), "{said}");
    assert_eq!(value(text, "g(Int64, lost(Int64))"), "1");
    assert_eq!(value(text, "g(Int64, 1, 2)"), "1");
    assert_eq!(value(text, "g(Int64, 1, true)"), "2");
    // Whether two lists are of one type, they do not say.
    let e = it(text, "g(Int64, List.nil(Int64), List.nil(Bool))").unwrap_err();
    assert!(matches!(e, EvalError::Unseen { .. }), "{e:?}");
    assert_eq!(value(text, "g(Int64, List.nil(Int64), 1)"), "2");
}

/// A type twice the size of the last, sixty times: it takes no more room, and
/// a call looks at a part of it only.
#[test]
fn a_type_may_be_large() {
    let text = "
data P :: Type --> Type --> Type
    p :: (A::Type) --> (B::Type) --> P(A, B)
end
function grow(n::Int64, A::Type)::Any
    match n == 0 :: Bool
        true => P.p(A, A)
        false => grow(n - 1, P(A, A))
    end
end
function f__1({A::Type}, x::P(A, A))::Int64
    1
end
function f__2(x::Int64)::Int64
    2
end
";
    assert_eq!(value(text, "f(Int64, grow(5, Int64))"), "1");
    let e = it(text, "f(Int64, grow(60, Int64))").unwrap_err();
    assert!(matches!(e, EvalError::Unseen { .. }), "{e:?}");
}

#[test]
fn operators_take_methods_for_what_they_do_not_have() {
    let text = "
function plus__1(a::Circle, b::Circle)::Circle
    a
end
function plus__2(a::Any, b::Any)::Int64
    0
end
";
    assert_eq!(value(text, "Circle(1.0) + Circle(2.0)"), "Circle(1.0)");
    assert_eq!(value(text, "1 + 2"), "3", "its own come first");
    assert_eq!(value(text, "1 + 2.0"), "0");
    let e = it("", "Circle(1.0) + Circle(2.0)").unwrap_err();
    assert!(matches!(e, EvalError::Operands { .. }));
    let equal = "function same__1(a::Circle, b::Circle)::Bool\n    true\nend\n";
    let e = it(equal, "Circle(1.0) == Circle(2.0)").unwrap_err();
    assert!(matches!(e, EvalError::NotYet(_)), "{e:?}");
    assert_eq!(value(equal, "Nat.zero == Nat.zero"), "true");
}

/// A vector keeps its element type, so a method can ask for it (SP-016).
#[test]
fn a_method_may_ask_what_a_vector_is_of() {
    let text = "
function of__1(v::Vector(Float64))::Int64
    1
end
function of__2(v::Vector(Int64))::Int64
    2
end
function of__3(v::Vector(List(Int64)))::Int64
    3
end
function has({A::Type}, x::A, v::Vector(A))::Bool
    true
end
function holds__1({A::Type}, x::A, v::Vector(A))::Int64
    4
end
";
    assert_eq!(value(text, "of([1.0])"), "1");
    assert_eq!(value(text, "of([1])"), "2");
    assert_eq!(
        value(text, "of(Float64[])"),
        "1",
        "an empty one says it too"
    );
    assert_eq!(value(text, "of(List(Int64)[List.nil(Int64)])"), "3");
    assert_eq!(value(text, "holds(Int64, 1, [2])"), "4");
    // Julia: `[]` is a `Vector{Any}`, which these methods do not take.
    assert!(matches!(
        it(text, "of([])"),
        Err(EvalError::NoMethod { .. })
    ));
}

/// `T[…]` takes what is within `T` (Array Values), and `T` alone below.
#[test]
fn a_vector_of_an_abstract_type() {
    let text = format!(
        "{SHAPES}
function of__1(v::Vector(Real))::Int64
    1
end
function of__2(v::Vector(Shape))::Int64
    2
end
function within__1({{A<:Shape}}, v::Vector(A))::Int64
    3
end
function kind__1(A<:Real)::Int64
    1
end
function kind__2(A::Type)::Int64
    0
end
"
    );
    for (call, v) in [
        ("of(Real[1, 2.0])", "1"),
        ("of(Shape[Circle(1.0), Square(2.0), Circle(3.0)])", "2"),
        ("within(Round, Round[Circle(1.0)])", "3"),
        ("within(Circle, [Circle(1.0)])", "3"),
        ("length(Real[])", "0"),
        // A type among the elements is one of `Type`, whichever it is.
        ("length(Any[Int64, Float64])", "2"),
        ("kind(Int64)", "1"),
        ("kind(Vector(Int64))", "0"),
    ] {
        assert_eq!(value(&text, call), v, "{call}");
    }
    for call in [
        "Real[1, true]",
        "Round[Circle(1.0), Square(2.0)]",
        "Vector(Real)[[1]]",
        "Int64[1.0]",
    ] {
        let e = it(&text, call).unwrap_err();
        assert!(matches!(e, EvalError::NotAnElement { .. }), "{call}: {e}");
    }
    let e = it(&text, "of([1])").unwrap_err();
    assert!(matches!(e, EvalError::NoMethod { .. }), "{e}");
}

/// `getindex` for other than a vector's own operands is its methods.
#[test]
fn getindex_takes_methods_for_what_it_does_not_have() {
    let text = "
function getindex__1(v::Vector(Float64), i::Nat)::Int64
    7
end
";
    assert_eq!(value(text, "[1.0][Nat.zero]"), "7");
    assert!(matches!(
        it(text, "[1][Nat.zero]"),
        Err(EvalError::NoMethod { .. })
    ));
    assert!(matches!(
        it(text, "[1.0][1]"),
        Err(EvalError::NotAnIndex(_))
    ));
}

/// The trace has each call once, and names what else a world decides.
#[test]
fn the_trace_says_what_was_read() {
    let p = program(&format!(
        "{AREA}\nconst it::Bool = total(Circle(1.0), Square(1.0)) == total(Circle(2.0), Square(1.0))\n"
    ));
    let (r, t) = p.traced(&p.world);
    assert_eq!(r.unwrap().text, "false");
    let circle = Ty::Tuple(vec![Ty::values_of(&sample_nominal("Circle"))]);
    assert_eq!(t.calls.len(), 2);
    assert_eq!(t.calls[0].caller, Some(p.ids["total"]));
    assert_eq!(t.calls[0].generic, sample_nominal("area"));
    assert_eq!(t.calls[0].args, circle);
    assert_eq!(t.calls[0].reached, [p.ids["area__1"]]);
    assert_eq!(t.structs, ["Circle", "Square"].map(sample_nominal).into());
    assert!(t.absent.is_empty());

    // A world from before the generic function.
    let (r, t) = p.traced(&NoMethods);
    assert_eq!(r, Err(EvalError::NoGeneric("area".into())));
    assert_eq!(t.absent, [sample_nominal("area")].into());

    let p = program("test plain = 1 + 1 == 2\n");
    let (r, t) = test_in(&p.records, &p.world, &p.ids["plain"], Limits::default());
    assert!(r.is_ok());
    assert_eq!(t, Trace::default());
}

/// A tail call through a generic function needs no depth, and no recursion
/// overflows the thread's stack.
#[test]
fn recursion_through_a_generic_function() {
    let text = "
function sum__1(n::Int64, done::Int64)::Int64
    match n == 0 :: Bool
        true => done
        false => sum(n - 1, done + n)
    end
end
function deep__1(n::Int64)::Int64
    match n == 0 :: Bool
        true => 0
        false => 1 + deep(n - 1)
    end
end
const it::Int64 = sum(50000, 0)
const far::Int64 = deep(50000)
";
    let run = move || {
        let p = program(text);
        let shallow = Limits {
            depth: 10,
            ..Limits::default()
        };
        let r = eval_in(&p.records, &p.world, &p.ids["it"], shallow).0;
        assert_eq!(r.unwrap().text, "1250025000");
        let r = eval_in(&p.records, &p.world, &p.ids["far"], Limits::default()).0;
        assert_eq!(r.unwrap().text, "50000");
    };
    let t = std::thread::Builder::new().stack_size(256 * 1024);
    t.spawn(run).unwrap().join().unwrap();
}

/// A parameter: its text, which arguments fit, whether a run sees it, and
/// whether it is one type.
type Param = (&'static str, &'static [usize], bool, bool);

const ARGS: [&str; 9] = [
    "7",
    "true",
    "Nat.zero",
    "List.nil(Int64)",
    "List.cons(Bool, true, List.nil(Bool))",
    "Circle(1.0)",
    "2.0",
    "Array.empty(Int64)",
    "Array.empty(Array(Bool))",
];

const PARAMS: [Param; 10] = [
    ("Any", &[0, 1, 2, 3, 4, 5, 6, 7, 8], true, false),
    ("Int64", &[0], true, true),
    ("Bool", &[1], true, true),
    ("Nat", &[2], true, true),
    ("Circle", &[5], true, true),
    ("Number", &[6], true, true),
    ("List(Int64)", &[3], false, true),
    ("Array(Int64)", &[7], true, true),
    ("Array(Array(Bool))", &[8], true, true),
    ("Array(List(Int64))", &[], true, true),
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Against a count by hand: the method that runs takes these arguments
    /// by its declared types, and no other that takes them is more specific.
    /// A method out of reach changes neither the result nor the steps.
    #[test]
    fn the_method_that_runs_fits(
        table in prop::collection::btree_set(prop::collection::vec(0..PARAMS.len(), 1..3), 0..7),
        args in prop::collection::vec(0..ARGS.len(), 1..3),
    ) {
        let table: Vec<Vec<usize>> = table.into_iter().collect();
        let text = |skip: Option<usize>| {
            let mut out = String::new();
            for (i, m) in table.iter().enumerate().filter(|(i, _)| Some(*i) != skip) {
                let ps: Vec<String> =
                    m.iter().enumerate().map(|(k, p)| format!("x{k}::{}", PARAMS[*p].0)).collect();
                out += &format!("function f__{i}({})::Int64\n    {i}\nend\n", ps.join(", "));
            }
            let given: Vec<&str> = args.iter().map(|a| ARGS[*a]).collect();
            // `f` exists in every world.
            out + &format!("function f__z(a::Any, b::Any, c::Any)::Int64\n    0\nend\nconst it::Int64 = f({})\n", given.join(", "))
        };
        let p = program(&text(None));
        let (r, trace) = p.traced(&p.world);

        let same_arity = |m: &&Vec<usize>| m.len() == args.len();
        let takes = |m: &[usize]| m.iter().zip(&args).all(|(p, a)| PARAMS[*p].1.contains(a));
        // What a run cannot see may fit.
        let may = |m: &[usize]| {
            m.iter().zip(&args).all(|(p, a)| !PARAMS[*p].2 || PARAMS[*p].1.contains(a))
        };
        let below = |m: &[usize], n: &[usize]| {
            m != n && m.iter().zip(n).all(|(a, b)| a == b || PARAMS[*b].0 == "Any")
        };
        let blind = table.iter().filter(same_arity).any(|m| {
            may(m) && m.iter().any(|p| !PARAMS[*p].2)
        });
        let fits: Vec<&Vec<usize>> =
            table.iter().filter(same_arity).filter(|m| takes(m)).collect();
        let best: Vec<&Vec<usize>> =
            fits.iter().copied().filter(|m| !fits.iter().any(|n| below(n, m))).collect();
        match &r {
            Ok(run) => {
                let i: usize = run.text.parse().unwrap();
                prop_assert!(!blind && takes(&table[i]));
                prop_assert!(matches!(best[..], [m] if *m == table[i]));
            }
            Err(EvalError::NoMethod { .. }) => prop_assert!(!blind && fits.is_empty()),
            Err(EvalError::Ambiguous { methods, .. }) => {
                prop_assert!(!blind);
                prop_assert_eq!(*methods, best.len());
            }
            Err(EvalError::Unseen { .. }) => prop_assert!(blind),
            Err(e) => prop_assert!(false, "{}", e),
        }
        let out = (0..table.len()).find(|i| {
            !trace.calls[0].reached.contains(&p.ids[&format!("f__{i}")])
        });
        if let Some(i) = out {
            let q = program(&text(Some(i)));
            prop_assert_eq!(q.traced(&q.world), (r, trace));
        }
    }
}

/// `Circle <: Round <: Shape`, `Square <: Shape`, `Vec(A) <: Seq(A)`.
const SHAPES: &str = "
# Circle <: Round
# Square <: Shape
abstract Shape
abstract Round <: Shape
abstract Seq::Type --> Type
data Vec::(A::Type) --> Type <: Seq(A)
    vempty::(A::Type) --> Vec(A)
    vone::(A::Type) --> A --> Vec(A) --> Vec(A)
end
function sort__1(x::Any)::Int64
    0
end
function sort__2(x::Shape)::Int64
    1
end
function sort__3(x::Round)::Int64
    2
end
function sort__4(x::Real)::Int64
    3
end
function sort__5(x::Integer)::Int64
    4
end
function sort__6({A::Type}, x::Seq(A))::Int64
    5
end
function sort__7(x::Seq(Int64))::Int64
    6
end
function sort__8({A<:Shape}, x::Seq(A))::Int64
    7
end
function both__1({A<:Real}, x::A, y::A)::Int64
    1
end
function both__2({A::Type}, x::Any, y::Any)::Int64
    0
end
";

#[test]
fn a_method_for_an_abstract_type_takes_what_is_within_it() {
    for (call, v) in [
        ("sort(Circle(1.0))", "2"),
        ("sort(Square(1.0))", "1"),
        ("sort(Unit)", "0"),
        ("sort(1)", "4"),
        ("sort(1.5)", "3"),
        ("sort(true)", "0"),
        ("sort(Vec.vone(Int64, 1, Vec.vempty(Int64)))", "6"),
        ("sort(Float64, Vec.vempty(Float64))", "5"),
        ("sort(Circle, Vec.vempty(Circle))", "7"),
        // Type arguments compare exactly: this is no `Seq(Int64)`.
        ("sort(Integer, Vec.vempty(Integer))", "5"),
        ("sort(Round, Vec.vempty(Round))", "7"),
        ("sort(Shape, Vec.vempty(Shape))", "7"),
        ("both(Real, 1, 2)", "1"),
        ("both(Real, 1.0, 2.0)", "1"),
        ("both(Real, 1, 2.0)", "0"),
        ("both(Bool, true, false)", "0"),
    ] {
        assert_eq!(value(SHAPES, call), v, "{call}");
    }
}

/// Structs with type parameters: a value says its kept arguments (B-126).
#[test]
fn a_struct_is_asked_for_its_type_arguments() {
    let text = "
struct Dual(T<:Real) <: Real
    value::T
end
struct Quiet({T<:Real})
    value::T
end
struct Tag(T::Type)
end
struct Pair(A::Type, {B::Type})
    b::B
end
function what__1(x::Any)::Int64
    0
end
function what__2({T<:Real}, x::Dual(T))::Int64
    1
end
function what__3(x::Dual(Float64))::Int64
    2
end
function what__4(x::Tag(Int64))::Int64
    3
end
function what__5({B::Type}, x::Pair(Int64, B))::Int64
    4
end
function what__6(T<:Dual(Float64))::Int64
    5
end
function up__1(x::Real)::Int64
    1
end
function up__2(x::Any)::Int64
    0
end
function value(d::Dual(Float64))::Float64
    match d :: Dual
        Dual(_, v) => v
    end
end
function held(q::Quiet(Float64))::Float64
    match q :: Quiet
        Quiet(_, v) => v
    end
end
";
    for (e, v) in [
        ("what(Dual(Float64, 1.0))", "2"),
        ("what(Int64, Dual(Int64, 1))", "1"),
        ("what(Quiet(Int64, 1))", "0"),
        ("what(Tag(Int64)())", "3"),
        ("what(Tag(Bool)())", "0"),
        ("what(Tag(Int64))", "0"),
        ("what(Bool, Pair(Int64, Bool, true))", "4"),
        ("what(Dual(Float64))", "5"),
        ("up(Dual(Int64, 1))", "1"),
        ("up(Dual(Int64))", "0"),
        ("value(Dual(Float64, 1.5))", "1.5"),
        ("held(Quiet(Float64, 1.5))", "1.5"),
        // The first argument is the type, the rest are the fields.
        (
            "let d = Dual(Float64)\n d(1.5) == Dual(Float64, 1.5)\n end",
            "true",
        ),
        ("Dual(Int64, 1) == Dual(Int64, 2)", "false"),
        ("Tag(Int64)() == Tag(Bool)()", "false"),
        ("Dual(Int64, 1)", "Dual(Int64, 1)"),
        ("Dual(Int64, 1) == Dual(Real, 1)", "false"),
        // An erased one is no part of the value.
        ("Quiet(Int64, 1) == Quiet(Real, 1)", "true"),
    ] {
        assert_eq!(value(text, e), v, "{e}");
    }
}

/// A run notes the types above its arguments: with another parent, the same
/// call can reach another method.
#[test]
fn a_run_names_the_types_above_its_arguments() {
    let p = program(&format!("{SHAPES}\nconst it::Any = sort(Circle(1.0))\n"));
    let (r, trace) = p.traced(&p.world);
    assert_eq!(r.unwrap().text, "2");
    for n in ["Circle", "Round", "Shape"] {
        assert!(trace.structs.contains(&sample_nominal(n)), "{n}");
    }
    assert!(!trace.structs.contains(&sample_nominal("Square")));
    let call = trace.calls.iter().find(|c| c.reached.len() == 1).unwrap();
    for n in ["Circle", "Round", "Shape"] {
        assert!(call.types.contains_key(&sample_nominal(n).to_hex()), "{n}");
    }
    // Also when no method asks for one of them.
    let text = "function plain__1(x::Any)::Int64\n    0\nend";
    let p = program(&format!(
        "{SHAPES}\n{text}\nconst it::Any = plain(Circle(1.0))\n"
    ));
    let (r, trace) = p.traced(&p.world);
    assert_eq!(r.unwrap().text, "0");
    for n in ["Circle", "Round", "Shape"] {
        assert!(trace.structs.contains(&sample_nominal(n)), "{n}");
    }
    let moved = SHAPES.replace("Circle <: Round", "Circle <: Shape");
    assert_eq!(value(&moved, "sort(Circle(1.0))"), "1");
}

/// `A<:Real` compares the type that is given; `{A<:Real}` does not see it.
#[test]
fn a_type_that_is_the_argument_is_within_its_bound() {
    let text = "
function zero__1(A<:Real)::Int64
    1
end
function zero__2(A<:Integer)::Int64
    2
end
function zero__3(A<:Float64)::Int64
    3
end
function zero__4(A::Type)::Int64
    0
end
function zero__5(A<:Shape)::Int64
    4
end
function like__1(A<:Real, x::A)::Int64
    1
end
function like__2(A::Type, x::Any)::Int64
    0
end
function hidden__1({A<:Real})::Int64
    1
end
function under__1({A<:Round}, x::A)::Int64
    1
end
function pass({A::Type})::Int64
    zero(A)
end
function told(A::Type)::Int64
    zero(A)
end
";
    let text = format!("{SHAPES}\n{text}");
    for (call, v) in [
        ("zero(Int64)", "2"),
        ("zero(Integer)", "2"),
        ("zero(Float64)", "3"),
        ("zero(AbstractFloat)", "1"),
        ("zero(Real)", "1"),
        ("zero(Bool)", "0"),
        ("zero(List(Int64))", "0"),
        ("zero(Circle)", "4"),
        ("zero(Round)", "4"),
        ("zero(Unit)", "0"),
        ("told(UInt64)", "2"),
        ("like(Int64, 1)", "1"),
        ("like(Bool, true)", "0"),
        ("under(Circle, Circle(1.0))", "1"),
    ] {
        assert_eq!(value(&text, call), v, "{call}");
    }
    let stopped = |e: &str| it(&text, e).unwrap_err();
    let none = stopped("under(Square, Square(1.0))");
    assert!(matches!(none, EvalError::NoMethod { .. }), "{none}");
    // What was erased is not known, and never passed over.
    for call in ["hidden(Int64)", "hidden(Bool)", "pass(Int64)"] {
        let e = stopped(call);
        assert!(
            matches!(e, EvalError::Unseen { .. } | EvalError::Erased),
            "{call}: {e}"
        );
    }
}

/// `T<:P` is asked when a type is given for `T`, as Julia asks it at
/// construction: a value says its type, and dispatch believes it.
#[test]
fn bounds_hold_at_construction() {
    let text = "
abstract Shape
struct Disc <: Shape
end
struct Dual(T<:Real)
    v::T
    d::T
end
struct Boxed(S<:Shape)
    s::S
end
struct Hides({T<:Real})
    v::T
end
struct Pair(T::Type, S<:Vector(T))
    s::S
end
data Tree :: (T<:Real) --> Type
    leaf :: (T<:Real) --> T --> Tree(T)
    tall :: (T<:Integer) --> T --> Tree(T)
end
const Yes::Type = Bool
";
    for (e, v) in [
        ("Dual(Float64, 1.0, 2.0)", "Dual(Float64, 1.0, 2.0)"),
        ("Dual(Real, 1, 2.0)", "Dual(Real, 1, 2.0)"),
        ("Dual(Int64)", "Dual(Int64)"),
        ("Boxed(Disc, Disc())", "Boxed(Disc, Disc)"),
        ("Tree.leaf(Float64, 1.0)", "leaf(Float64, 1.0)"),
        (
            "Pair(Int64, Vector(Int64), [1])",
            "Pair(Int64, Vector(Int64), [1])",
        ),
        // Erased, so that a run does not see it: the type checker does.
        ("Hides(Bool, true)", "Hides(true)"),
    ] {
        assert_eq!(value(text, e), v, "{e}");
    }
    for (e, says) in [
        (
            "Dual(Bool, true, true)",
            "Bool is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Dual(Bool)",
            "Bool is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Dual(Yes, true, true)",
            "Bool is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Dual(Number, 1, 2)",
            "Number is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Dual(Any, 1, 2)",
            "Any is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Dual(1, 1, 2)",
            "1 is not within Real, which `Dual` asks of its type parameter",
        ),
        (
            "Boxed(Int64, 1)",
            "Int64 is not within Shape, which `Boxed` asks of its type parameter",
        ),
        (
            "Tree(Bool)",
            "Bool is not within Real, which `Tree` asks of its type parameter",
        ),
        (
            "Tree.leaf(Bool, true)",
            "Bool is not within Real, which `Tree` asks of its type parameter",
        ),
        (
            "Tree.tall(Float64, 1.0)",
            "Float64 is not within Integer, which `Tree` asks of its type parameter",
        ),
        (
            "[Tree.leaf(Float64, 1.0), Tree.tall(Float64, 1.0)]",
            "Float64 is not within Integer, which `Tree` asks of its type parameter",
        ),
        (
            "Pair(Float64, Vector(Int64), [1])",
            "Vector(Int64) is not within Vector(Float64), which `Pair` asks of its type parameter",
        ),
    ] {
        let found = it(text, e).map_err(|e| e.to_string());
        assert_eq!(found, Err(says.into()), "{e}");
    }
}

/// The parent that settled a bound is part of what a run read.
#[test]
fn a_bound_says_what_it_read() {
    let text = "
abstract Shape
struct Disc <: Shape
end
struct Boxed(S<:Shape)
    s::S
end
const it::Any = Boxed(Disc)
";
    let p = program(text);
    let (r, trace) = p.traced(&p.world);
    assert!(r.is_ok());
    for n in ["Shape", "Disc", "Boxed"] {
        assert!(trace.structs.contains(&id_of(n)), "{n}");
    }
}
