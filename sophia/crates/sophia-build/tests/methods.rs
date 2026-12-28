//! Generic functions from files: they run, and a result is kept as long as
//! the calls behind it reach the same methods (B-131, SR-85, SR-89).

use sophia_build::{BuildError, TestRun, Tree, test_store};
use sophia_hash::Digest;
use sophia_interface::{Interface, Key};
use sophia_store::dispatch::{DISPATCH, decode_dispatch};
use sophia_store::sqlite::Sqlite;
use sophia_store::{Backend, Store};

fn tree(files: &[(&str, &str)]) -> Tree {
    Tree {
        config: include_str!("../../../lang/sophialang.toml").into(),
        files: files
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect(),
    }
}

const SHAPES: &str = "namespace geo
struct Circle
    r::Float64
end
struct Square
    side::Float64
end
generic area
method area(c::Circle)::Float64
    match c :: Circle
        Circle(r) => 3.0 * r * r
    end
end
method area(s::Square)::Float64
    match s :: Square
        Square(a) => a * a
    end
end
generic describe
method describe(x::Any)::Int64
    0
end
";

const TESTS: &str = "namespace t
function twice(c::geo.Circle)::Float64
    geo.area(c) + geo.area(c)
end
test circle = twice(geo.Circle(1.0)) == 6.0
test square = geo.area(geo.Square(2.0)) == 4.0
test plain = 1 + 1 == 2
test any = geo.describe(geo.Circle(1.0)) == 0
";

fn write<B: Backend>(store: &Store<B>, shapes: &str, more: &str) {
    let files = [("shapes.sph", shapes), ("t.sph", TESTS), ("more.sph", more)];
    let plan = tree(&files).plan().unwrap_or_else(|e| panic!("{e}"));
    plan.write(store).unwrap();
}

/// The tests that ran, and those that failed, by their last names.
fn run<B: Backend>(store: &Store<B>, world: Option<Digest>) -> (String, String, TestRun) {
    let r = test_store(store, Default::default(), world).unwrap();
    let names = |f: &dyn Fn(&sophia_build::TestResult) -> bool| {
        let found = r.results.iter().filter(|t| f(t));
        let found: Vec<&str> = found.map(|t| t.name.rsplit('.').next().unwrap()).collect();
        found.join(" ")
    };
    (names(&|t| !t.kept), names(&|t| t.problem.is_some()), r)
}

fn store() -> Store<Sqlite> {
    Store::new(Sqlite::open_in_memory().unwrap())
}

#[test]
fn a_folder_runs_its_generic_functions() {
    let plan = tree(&[("shapes.sph", SHAPES), ("t.sph", TESTS)])
        .plan()
        .unwrap();
    for t in plan.run_tests(Default::default()) {
        assert_eq!(t.problem, None, "{}", t.name);
    }
    let bad = "namespace b
test none = geo.area(3) == 1.0
test shown = geo.Circle(1.0) == geo.Circle(2.0)
";
    let plan = tree(&[("shapes.sph", SHAPES), ("b.sph", bad)]);
    let r = plan.plan().unwrap().run_tests(Default::default());
    assert_eq!(r[0].problem.as_deref(), Some("no method for `geo.area`(3)"));
    assert_eq!(
        r[1].problem.as_deref(),
        Some("it is false, for Circle(1.0) and Circle(2.0)")
    );
}

/// The P0 gate's demonstration 3, from text to result: a method table
/// changes, the results that rest on the change are found by count, and the
/// earlier world still gives what it gave.
#[test]
fn an_earlier_world_reproduces_its_results() {
    let s = store();
    write(&s, SHAPES, "namespace more\n");
    let (ran, failed, first) = run(&s, None);
    assert_eq!((&ran[..], &failed[..]), ("any circle plain square", ""));
    let seq = s.last_seq().unwrap();
    let (ran, _, again) = run(&s, None);
    assert_eq!(ran, "", "nothing changed");
    assert_eq!(again.world, first.world);
    assert_eq!(s.last_seq().unwrap(), seq, "and nothing is written");

    // A method that no recorded call can reach: the table has moved, and
    // every result is kept.
    let square = "namespace more
struct Triangle
    base::Float64
end
method geo.area(t::Triangle)::Float64
    1.0
end
method geo.area(x::Any, y::Any)::Float64
    2.0
end
method geo.area(x::Any)::Float64
    3.0
end
";
    write(&s, SHAPES, square);
    let (ran, failed, moved) = run(&s, None);
    assert_ne!(moved.world, first.world);
    assert_eq!((&ran[..], &failed[..]), ("", ""), "0 of 4 ran");

    // One that is more specific for a call: that test alone runs.
    let special = format!("{square}method geo.describe(c::geo.Circle)::Int64\n    1\nend\n");
    write(&s, SHAPES, &special);
    let (ran, failed, _) = run(&s, None);
    assert_eq!((&ran[..], &failed[..]), ("any", "any"), "1 of 4 ran");

    // Another body of a method that was reached, through a function.
    let other = SHAPES.replace("3.0 * r * r", "4.0 * r * r");
    write(&s, &other, &special);
    let (ran, failed, _) = run(&s, None);
    assert_eq!((&ran[..], &failed[..]), ("circle", "any circle"));

    // Files are the truth here, so the store has dropped the old body
    // (SR-146), and says so. Nothing is written.
    let seq = s.last_seq().unwrap();
    let (ran, failed, old) = run(&s, Some(first.world));
    assert_eq!(
        (&ran[..], &failed[..]),
        ("any circle plain square", "circle square")
    );
    let problem = old.results[1].problem.as_deref().unwrap();
    assert!(
        problem.starts_with("a method of `geo.area` in this world is no longer in the store"),
        "{problem}"
    );
    assert_eq!(s.last_seq().unwrap(), seq);

    // Back to the first files: the same world, and its results are still
    // known. In a new store they give it again.
    write(&s, SHAPES, "namespace more\n");
    let (ran, failed, back) = run(&s, None);
    assert_eq!(back.world, first.world);
    assert_eq!((&ran[..], &failed[..]), ("", ""));
    let fresh = store();
    write(&fresh, SHAPES, "namespace more\n");
    assert_eq!(run(&fresh, None).2.world, first.world);
}

/// The same where the store is the truth: it drops nothing, so an earlier
/// world runs at any time.
#[test]
fn a_store_that_is_the_truth_runs_an_earlier_world() {
    let i = Interface::open(Sqlite::open_in_memory().unwrap(), "t").unwrap();
    let shapes = SHAPES.strip_prefix("namespace geo\n").unwrap();
    i.create_text(&Key::ns("geo"), "area", shapes).unwrap();
    let tests = TESTS.strip_prefix("namespace t\n").unwrap();
    i.create_text(&Key::ns("t"), "twice", tests).unwrap();
    let (ran, failed, first) = run(i.store(), None);
    assert_eq!((&ran[..], &failed[..]), ("any circle plain square", ""));

    let key = Key::name("geo.area");
    let (text, version) = i.fetch_text(&key).unwrap();
    let other = text.replace("3.0 * r", "4.0 * r");
    assert_ne!(other, text);
    i.write_text(&key, version, &other).unwrap();
    let (ran, failed, now) = run(i.store(), None);
    assert_eq!((&ran[..], &failed[..]), ("circle", "circle"));

    let seq = i.store().last_seq().unwrap();
    let (ran, failed, old) = run(i.store(), Some(first.world));
    assert_eq!((&ran[..], &failed[..]), ("any circle plain square", ""));
    assert_eq!(old.world, first.world);
    assert_eq!(run(i.store(), Some(now.world)).1, "circle");
    assert_eq!(i.store().last_seq().unwrap(), seq, "nothing is written");
    let prefix = &first.world.to_hex()[..16];
    assert_eq!(i.store().find_world(prefix).unwrap(), first.world);
    assert!(i.store().find_world("").is_err(), "more than one");
}

/// One fact for each different call, with the methods the run reached.
#[test]
fn calls_are_recorded_as_facts() {
    let s = store();
    write(&s, SHAPES, "namespace more\n");
    let (.., r) = run(&s, None);
    let twice = s.resolve("t.twice").unwrap().unwrap().target.digest();
    let facts = s.read(|tx| tx.facts_of(&twice)).unwrap();
    let calls: Vec<_> = facts.iter().filter(|f| f.kind == DISPATCH).collect();
    assert_eq!(calls.len(), 1, "two calls of the same types");
    let d = decode_dispatch(calls[0]).unwrap();
    assert_eq!(d.world, r.world);
    assert_eq!(d.reached.len(), 1);
    assert!(!s.is_stale(calls[0]).unwrap());
}

#[test]
fn a_world_without_the_generic_function() {
    let s = store();
    let before = SHAPES.split("generic area").next().unwrap();
    let old = tree(&[("shapes.sph", before)]);
    old.plan().unwrap().write(&s).unwrap();
    let first = run(&s, None).2.world;
    write(&s, SHAPES, "namespace more\n");
    let (_, failed, r) = run(&s, Some(first));
    assert_eq!(failed, "any circle square");
    let square = r.results.iter().find(|t| t.name == "t.square").unwrap();
    let problem = square.problem.as_deref();
    assert_eq!(
        problem,
        Some("`geo.area` is not defined in this world, or has no methods")
    );
}

fn refusals(more: &str) -> Vec<String> {
    match tree(&[("shapes.sph", SHAPES), ("m.sph", more)]).plan() {
        Err(BuildError::Sources(es)) => es.iter().map(|e| e.to_string()).collect(),
        Err(e) => panic!("{e}"),
        Ok(_) => Vec::new(),
    }
}

const ERASED: &str = "a type argument that its type erases (`m.List` keeps it when it is declared with `(A::Type)` instead of `{A::Type}`)";

/// SP-016, option 3: `Array` keeps its type argument, so methods can ask for
/// it, also for an empty one, and for the same one twice.
#[test]
fn methods_ask_for_a_kept_type_argument() {
    let text = "namespace m
data Array :: Type --> Type
    empty :: (A::Type) --> Array(A)
    push :: (A::Type) --> A --> Array(A) --> Array(A)
end
data List :: Type --> Type
    nil :: {A::Type} --> List(A)
end
const Floats::Type = Array(Float64)
generic kind
method kind({A::Type}, xs::Array(A))::String
    \"any\"
end
method kind({A::Type}, xs::Floats)::String
    \"floats\"
end
method kind({A::Type}, xs::Array(Array(A)))::String
    \"nested\"
end
method kind({A::Type}, xs::Array(List(Int64)))::String
    \"lists\"
end
generic join
method join({A::Type}, xs::Array(A), ys::Array(A))::Bool
    true
end
method join({A::Type}, xs::Any, ys::Any)::Bool
    false
end
function none(A::Type)::Array(A)
    Array.empty(A)
end
test float = kind(Float64, none(Float64)) == \"floats\"
test pushed = kind(Float64, Array.push(Float64, 1.0, none(Float64))) == \"floats\"
test int = kind(Int64, none(Int64)) == \"any\"
test deep = kind(Int64, none(Array(Int64))) == \"nested\"
test inner = kind(Int64, none(List(Int64))) == \"lists\"
test other = kind(Int64, none(List(Float64))) == \"any\"
test same = join(Int64, none(Int64), none(Int64))
test differ = join(Int64, none(Int64), none(Float64)) == false
test equal = none(Int64) == none(Int64)
function equals(a::Any, b::Any)::Bool
    a == b
end
test unequal = equals(none(Int64), none(Float64)) == false
test shown = equals(none(Array(Int64)), none(Floats))
";
    let r = tree(&[("m.sph", text)]).plan();
    for t in r.unwrap().run_tests(Default::default()) {
        let problem = t.problem.as_deref();
        let shown = "it is false, for empty(Array(Int64)) and empty(Array(Float64))";
        let expected = (t.name == "m.shown").then_some(shown);
        assert_eq!(problem, expected, "{}", t.name);
    }
    // What a value keeps cannot be erased before it.
    let erased = "function f({A::Type})::Array(List(A))
    Array.empty(List(A))
end
";
    let e = refusals(&format!("{text}{erased}"));
    let used = "is erased (usage 0), and is used where a value is computed";
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].ends_with(&format!("`m.f`: `A` {used}")), "{e:?}");
    // One method within another, and two that cross.
    let more = |params: &str| {
        let m = format!("method join({{A::Type}}, {params})::Bool\n    true\nend\n");
        refusals(&format!("{text}{m}")).len()
    };
    assert_eq!(more("xs::Floats, ys::Floats"), 0);
    assert_eq!(more("xs::Floats, ys::Any"), 1);
    assert_eq!(more("xs::Array(Int64), ys::Array(Float64)"), 0);
}

/// `A` is the type inside the array, and the value is within it (SP-016).
#[test]
fn a_value_is_within_a_type_argument() {
    let text = "namespace m
data Array :: Type --> Type
    empty :: (A::Type) --> Array(A)
    push :: (A::Type) --> A --> Array(A) --> Array(A)
end
generic f
method f({A::Type}, x::A, xs::Array(A))::String
    \"fits\"
end
method f({A::Type}, x::Any, xs::Any)::String
    \"any\"
end
function none(A::Type)::Array(A)
    Array.empty(A)
end
test exact = f(Int64, 1, none(Int64)) == \"fits\"
test wide = f(Any, 1, none(Any)) == \"fits\"
test pushed = f(Any, 1, Array.push(Any, 2.5, none(Any))) == \"fits\"
test other = f(Any, 1, none(Float64)) == \"any\"
test inner = f(Any, none(Int64), none(Array(Any))) == \"any\"
";
    for t in tree(&[("m.sph", text)])
        .plan()
        .unwrap()
        .run_tests(Default::default())
    {
        assert_eq!(t.problem, None, "{}", t.name);
    }
    let more = |params: &[&str]| {
        let methods = params
            .iter()
            .map(|p| format!("method f({{A::Type}}, {p})::String\n    \"more\"\nend\n"));
        refusals(&format!("{text}{}", methods.collect::<String>())).len()
    };
    assert_eq!(more(&["x::Int64, xs::Array(Int64)"]), 0);
    assert_eq!(more(&["x::Int64, xs::Array(Any)"]), 0);
    assert_eq!(more(&["x::Int64, xs::Array(Float64)"]), 0);
    // `1` and an `Array(Any)` fit both. That the array is of `Int64` or `Any`
    // cannot be written, so a third method does not settle it either.
    assert_eq!(more(&["x::Int64, xs::Any"]), 1);
    assert_eq!(more(&["x::Int64, xs::Array(A)"]), 1);
}

#[test]
fn methods_that_no_call_could_choose_are_refused() {
    let list = "namespace m
data List :: Type --> Type
    nil :: {A::Type} --> List(A)
end
generic f
method f({A::Type}, xs::List(A))::Int64
    1
end
";
    assert_eq!(refusals(list), [""; 0]);
    for (params, why) in [
        ("xs::List(Int64)", ERASED),
        ("{A::Type}, xs::List(A), ys::List(A)", ERASED),
        ("g::Int64 --> Int64", "a function type"),
    ] {
        assert_eq!(
            refusals(&format!("{list}method f({params})::Int64\n    2\nend\n")),
            [format!(
                "m.sph:9:8: `m.f`: a call could not choose this method: its parameters name {why}"
            )]
        );
    }
}

#[test]
fn ambiguous_methods_are_refused() {
    let two = "namespace m
generic f
method f(x::Any, y::Int64)::Int64
    1
end
method f(x::Int64, y::Any)::Int64
    2
end
";
    let message = |at: &str, first: &str| {
        format!(
            "m.sph:{at}: `m.f`: some calls fit this method and the one at m.sph:{first}, and neither is more specific"
        )
    };
    assert_eq!(refusals(two), [message("6:8", "3:8")]);
    let meet = format!("{two}method f(x::Int64, y::Int64)::Int64\n    3\nend\n");
    assert_eq!(refusals(&meet), [""; 0]);
    // One type under two names.
    let same = "namespace m
const Number::Type = Float64
generic f
method f(x::Float64)::Int64
    1
end
method f(x::Number)::Int64
    2
end
";
    assert_eq!(refusals(same), [message("7:8", "4:8")]);
}

/// A type parameter can be passed on to a generic function, whose methods
/// may erase it. What is no type cannot, and an operator takes values.
#[test]
fn a_type_parameter_is_passed_on() {
    let list = "namespace m
data List :: Type --> Type
    nil :: {A::Type} --> List(A)
    cons :: {A::Type} --> A --> List(A) --> List(A)
end
generic size
method size({A::Type}, xs::List(A))::Int64
    match xs :: List
        nil(_) => 0
        cons(T, _, r) => 1 + size(T, r)
    end
end
function both({A::Type}, xs::List(A), ys::List(A))::Int64
    size(A, xs) + size(A, ys)
end
test three = both(Int64, List.cons(Int64, 7, List.nil(Int64)), List.nil(Int64)) == 1
";
    let plan = tree(&[("m.sph", list)]).plan();
    let r = plan.unwrap().run_tests(Default::default());
    assert_eq!(r[0].problem, None);
    let number = format!("{list}function f({{n::Int64}})::Int64\n    size(n)\nend\n");
    let used = "is erased (usage 0), and is used where a value is computed";
    assert_eq!(
        refusals(&number),
        [format!("m.sph:18:10: `m.f`: `n` {used}")]
    );
}

/// A method takes the arguments its body names, and may give a function.
#[test]
fn a_method_may_give_a_function() {
    let text = "namespace m
function plus(a::Int64, b::Int64)::Int64
    a + b
end
generic f
method f(x::Int64)::(Int64 --> Int64)
    plus(x)
end
method f(x::Int64, y::Int64)::Int64
    x * y
end
test one = f(3)(4) == 7
test two = f(3, 4) == 12
";
    let r = tree(&[("m.sph", text)]).plan();
    for t in r.unwrap().run_tests(Default::default()) {
        assert_eq!(t.problem, None, "{}", t.name);
    }
}

/// The type checker leaves an operator open where a method could take it.
#[test]
fn the_checker_leaves_room_for_methods() {
    let with = |body: &str| {
        let text = format!(
            "namespace m\ndata Nat :: Type\n    zero :: Nat\nend\nfunction f(n::Nat)::Any\n    {body}\nend\n"
        );
        let t = tree(&[("m.sph", &text)]);
        assert!(t.config.contains("types = \"simple\""));
        t.plan().map(|p| p.undecided.len())
    };
    assert_eq!(with("n == n").unwrap(), 0);
    assert_eq!(with("n + n").unwrap(), 1);
    assert_eq!(with("n + 1").unwrap(), 1);
    assert!(with("true + true").is_err());
}

const WITHIN: &str = "namespace m
abstract Shape
abstract Round <: Shape
struct Circle <: Round
    r::Float64
end
struct Square <: Shape
    side::Float64
end
generic name
method name(s::Shape)::Int64
    1
end
method name(r::Round)::Int64
    2
end
generic plain
method plain(x::Any)::Int64
    0
end
generic add
method add({T<:Real}, x::T, y::T)::Int64
    1
end
generic zero
method zero(T<:Integer)::Int64
    0
end
method zero(T<:AbstractFloat)::Float64
    0.0
end
test circle = name(Circle(1.0)) == 2
test square = name(Square(1.0)) == 1
test other = plain(Square(1.0)) == 0
test numbers = add(Int64, 1, 2) == 1
test zeros = zero(Float64) == 0.0
test many = length(Round[Circle(1.0), Circle(2.0)]) == 2
";

/// A program with abstract types runs. When a type gets another parent, the
/// tests that rest on it run again, and no others do (B-115).
#[test]
fn a_new_parent_runs_what_rests_on_it() {
    let store = store();
    let build = |text: &str| {
        let plan = tree(&[("m.sph", text)]).plan();
        plan.unwrap_or_else(|e| panic!("{e}"))
            .write(&store)
            .unwrap();
        let (ran, failed, _) = run(&store, None);
        (ran, failed)
    };
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(
        build(WITHIN),
        pair("circle many numbers other square zeros", "")
    );
    assert_eq!(build(WITHIN), pair("", ""));
    // `Circle` is no `Round` now: another method, and the test fails.
    let moved = WITHIN.replace("Circle <: Round", "Circle <: Shape");
    assert_eq!(build(&moved), pair("circle many", "circle many"));
    assert_eq!(build(WITHIN), pair("circle many", ""));
    // A type above: both structs are below `Shape`.
    let higher = WITHIN.replace(
        "abstract Shape\n",
        "abstract Thing\nabstract Shape <: Thing\n",
    );
    assert_eq!(build(&higher), pair("circle many other square", ""));
    // A new type below changes nothing.
    let more = format!("{higher}struct Ring <: Round\n    r::Float64\nend\n");
    assert_eq!(build(&more), pair("", ""));
}

const DUAL: &str = "namespace m
abstract Seq::Type --> Type
struct Dual(T<:Real) <: Real
    value::T
    slope::T
end
struct Quiet({T<:Real}) <: Real
    value::T
end
struct Cell(T::Type) <: Seq(T)
    held::T
end
struct Tag(T::Type)
end
data Tree(A::Type) <: Seq(A)
    leaf :: Tree(A)
    node :: Tree(A) --> A --> Tree(A) --> Tree(A)
end
generic kind
method kind(x::Any)::Int64
    0
end
method kind(x::Real)::Int64
    1
end
method kind({T<:Real}, x::Dual(T))::Int64
    2
end
method kind(x::Dual(Float64))::Int64
    3
end
method kind({T::Type}, x::Seq(T))::Int64
    4
end
method kind(x::Seq(Int64))::Int64
    5
end
method kind(x::Tag(Int64))::Int64
    6
end
function slope(d::Dual(Float64))::Float64
    match d :: Dual(Float64)
        Dual(_, _, s) => s
    end
end
function hidden(q::Quiet(Float64))::Float64
    match q :: Quiet
        Quiet(_, v) => v
    end
end
function size({A::Type}, t::Tree(A))::Int64
    match t :: Tree(A)
        leaf(_) => 0
        node(_, l, _, r) => size(A, l) + 1 + size(A, r)
    end
end
const half::Dual(Float64) = Dual(Float64, 0.5, 2.0)
test slope_of = slope(half) == 2.0
test erased_field = hidden(Quiet(Float64, 2.0)) == 2.0
test a_float = kind(half) == 3
test an_int = kind(Int64, Dual(Int64, 1, 2)) == 2
test erased = kind(Quiet(Float64, 1.0)) == 1
test parent = kind(Cell(Int64, 1)) == 5
test parent_open = kind(Float64, Cell(Float64, 1.0)) == 4
test tag = kind(Tag(Int64)()) == 6
test tag_other = kind(Tag(Float64)()) == 0
test tag_type = kind(Tag(Int64)) == 0
test tree = kind(Tree.leaf(Int64)) == 5
test sized = size(Int64, Tree.node(Int64, Tree.leaf(Int64), 3, Tree.leaf(Int64))) == 1
test same = Dual(Int64, 1, 2) == Dual(Int64, 1, 2)
test many = length(Dual(Int64)[Dual(Int64, 1, 2)]) == 1
";

/// A struct and a `data` with type parameters, built and run (B-126).
#[test]
fn type_parameters_choose_methods() {
    let store = store();
    let plan = tree(&[("m.sph", DUAL)]).plan();
    plan.unwrap_or_else(|e| panic!("{e}"))
        .write(&store)
        .unwrap();
    let (ran, failed, _) = run(&store, None);
    assert_eq!(failed, "");
    assert_eq!(ran.split(' ').count(), 14, "{ran}");
    assert_eq!(sophia_build::check_store(&store).unwrap(), []);
    // Without its parent, `Cell` fits no method for a `Seq`.
    let moved = DUAL.replace("struct Cell(T::Type) <: Seq(T)", "struct Cell(T::Type)");
    tree(&[("m.sph", &moved)])
        .plan()
        .unwrap()
        .write(&store)
        .unwrap();
    let (ran, failed, _) = run(&store, None);
    assert_eq!(
        (ran.as_str(), failed.as_str()),
        ("parent parent_open", "parent parent_open")
    );
}

#[test]
fn type_parameters_are_checked() {
    let found = |more: &str| {
        let found = refusals(&format!("{DUAL}{more}"));
        assert_eq!(found.len(), 1, "{more}\n{found:?}");
        found.into_iter().next().unwrap()
    };
    for (more, why) in [
        (
            "const c::Dual(Float64) = Dual(Float64, 1, 2.0)\n",
            "`1` has type `Int64`, where `Float64` is expected",
        ),
        (
            "const c::Dual(Float64) = Dual(Int64, 1, 2)\n",
            "has type `m.Dual(Int64)`, where `m.Dual(Float64)` is expected",
        ),
        (
            "const c::Any = Dual(Int64, 1, 2, 3)\n",
            "`m.Dual` gets 4 arguments, and takes 3",
        ),
        ("struct W(T::Type) <: Int64\nend\n", "no abstract type"),
        (
            "function f(d::Dual(Float64))::Float64\n match d :: Dual\n Dual(_, s) => s\n end\nend\n",
            "names 2 fields, and it has 3",
        ),
        (
            "function f(q::Quiet(Float64))::Type\n match q :: Quiet\n Quiet(t, _) => t\n end\nend\n",
            "`t` is erased (usage 0)",
        ),
        (
            "function f({T<:Real})::Type\n Dual(T)\nend\n",
            "`T` is erased (usage 0)",
        ),
        (
            "function f({T<:Real})::Any\n Tag(Dual(T))()\nend\n",
            "`T` is erased (usage 0)",
        ),
        (
            "generic g\nmethod g(q::Quiet(Int64))::Int64\n 1\nend\n",
            "(`m.Quiet` keeps it when it is declared with `(A::Type)` instead of `{A::Type}`)",
        ),
    ] {
        let found = found(more);
        assert!(found.contains(why), "{found}");
    }
    let text = format!(
        "{DUAL}function f(d::Dual(Float64))::Type\n match d :: Dual\n Dual(t, _, _) => t\n end\nend\n"
    );
    assert_eq!(refusals(&text), [""; 0]);
    // A type is given to a generic function also when it names an erased one.
    let text =
        format!("{DUAL}function f({{T<:Real}}, x::Tree(Dual(T)))::Int64\n kind(Dual(T), x)\nend\n");
    assert_eq!(refusals(&text), [""; 0]);
    let bare = tree(&[(
        "m.sph",
        "namespace m\nconst c::Dual = 1\nstruct Dual(T<:Real)\nend\n",
    )]);
    let e = bare.plan().err().unwrap().to_string();
    assert!(e.contains("(T::Below(Real))"), "{e}");
}

#[test]
fn abstract_types_are_checked() {
    let head = "namespace m\nabstract Shape\nabstract Round <: Shape\n";
    // Ambiguous: a `Round` twice fits both.
    let two = format!(
        "{head}generic f\nmethod f(x::Shape, y::Round)::Int64\n    1\nend\nmethod f(x::Round, y::Shape)::Int64\n    2\nend\n"
    );
    let found = refusals(&two);
    assert!(
        found.len() == 1 && found[0].contains("neither is more specific"),
        "{found:?}"
    );
    let third = format!("{two}method f(x::Round, y::Round)::Int64\n    3\nend\n");
    assert_eq!(refusals(&third), [""; 0]);
    for (text, why) in [
        ("struct A <: Int64\nend\n", "no abstract type"),
        ("struct A <: B\nend\nstruct B\nend\n", "no abstract type"),
        ("abstract A <: B\nabstract B <: A\n", "lead back"),
        (
            "generic f\nmethod f({T<:Real})::Int64\n    1\nend\n",
            "a bound of a type",
        ),
    ] {
        let text = format!("{head}{text}");
        let plan = tree(&[("m.sph", &text)]).plan();
        let e = plan.err().unwrap_or_else(|| panic!("{text}")).to_string();
        assert!(e.contains(why), "{e}");
    }
}

const METERS: &str = "namespace m
struct Meter
    n::Int64
end
function count(a::Meter)::Int64
    match a :: Meter
        Meter(x) => x
    end
end
method +(a::Meter, b::Meter)::Meter
    Meter(count(a) + count(b))
end
method -(a::Meter, b::Int64)::Meter
    Meter(count(a) - b)
end
method <(a::Meter, b::Meter)::Bool
    count(a) < count(b)
end
method length(a::Meter)::Int64
    count(a)
end
method getindex(a::Meter, k::Int64)::Int64
    count(a) * k
end
method map(f::Any, a::Meter)::Meter
    Meter(f(count(a)))
end
function double(x::Int64)::Int64
    x + x
end
test plus = Meter(1) + Meter(2) == Meter(3)
test minus = Meter(5) - 2 == Meter(3)
test less = Meter(1) < Meter(2)
test long = length(Meter(4)) == 4
test at = getindex(Meter(4), 3) == 12
test mapped = map(double, Meter(4)) == Meter(8)
test plain = 1 + 1 == 2
";

/// Methods of built-ins run, and leave the operators' own meaning alone.
#[test]
fn a_folder_runs_methods_of_built_ins() {
    let plan = tree(&[("m.sph", METERS)]).plan().unwrap();
    assert!(plan.unmatched.is_empty(), "{:?}", plan.unmatched);
    for r in plan.run_tests(Default::default()) {
        assert_eq!(r.problem, None, "{}", r.name);
    }
    let s = store();
    plan.write(&s).unwrap();
    let again = tree(&[("m.sph", METERS)])
        .plan()
        .unwrap()
        .write(&s)
        .unwrap();
    assert_eq!(again.store.members_changed, 0);
    // A method that is gone leaves the built-in.
    let less = METERS.replace("method length(a::Meter)::Int64\n    count(a)\nend\n", "");
    let less = less.replace("test long = length(Meter(4)) == 4\n", "");
    let report = tree(&[("m.sph", &less)]).plan().unwrap().write(&s).unwrap();
    assert_eq!(report.store.members_changed, 1);
    let length = sophialang_core::samples::builtin("length");
    assert!(s.methods(&length).unwrap().is_empty());
}

#[test]
fn what_a_method_of_a_built_in_may_not_be() {
    let refused = |m: &str| refusals(&format!("namespace geo\n{m}")).join("\n");
    for (method, why) in [
        (
            "method +(a::Int64, b::Int64)::Int64\n    a\nend",
            "`+`: `+` is built in: a method of it needs a parameter whose type is a `data`, a struct or an abstract type of the program",
        ),
        (
            "const N::Type = Int64\nmethod *(a::N, b::Any)::Int64\n    1\nend",
            "needs a parameter whose type",
        ),
        (
            "method <(a::Circle)::Bool\n    true\nend",
            "a method of the operator `<` takes two parameters",
        ),
        (
            "method ==(a::Circle, b::Circle)::Bool\n    true\nend",
            "methods of `==` are not supported yet",
        ),
        (
            "method +(a::Circle, b::Any)::Int64\n    1\nend\n\
             method +(a::Any, b::Circle)::Int64\n    2\nend",
            "neither is more specific",
        ),
        (
            "method +(a::Circle, b::Circle)::Int64\n    1\nend\n\
             method +(x::Circle, y::Circle)::Int64\n    2\nend",
            "has a method with these parameter types already",
        ),
    ] {
        let e = refused(method);
        assert!(e.contains(why), "{method}: {e}");
    }
    // A shorthand for a type of the tree counts as it.
    let short = "const C::Type = Circle\nmethod +(a::C, b::Int64)::Int64\n    1\nend";
    assert_eq!(refused(short), "");
    let plan = tree(&[(
        "m.sph",
        "namespace m\nfunction f(x::Int64)::Int64\n    length(x, x)\nend",
    )])
    .plan()
    .unwrap();
    assert_eq!(
        plan.unmatched,
        ["`m.f` calls `length` with 2 arguments, which no method of it takes"]
    );
}

/// The built-in `getindex` of vectors comes before every method (Array
/// Values), so a method that takes only what it takes is refused.
#[test]
fn a_getindex_that_would_never_be_reached() {
    let index = include_str!("../../../lang/std/index.sph");
    let refused = |m: &str| {
        let text = format!(
            "namespace v\nstruct M\n    xs::Vector(Float64)\nend\n\
             const I::Type = std.index.Index\n{m}"
        );
        match tree(&[("index.sph", index), ("v.sph", &text)]).plan() {
            Err(BuildError::Sources(es)) => es.iter().map(|e| e.to_string()).collect(),
            Err(e) => panic!("{e}"),
            Ok(_) => Vec::new(),
        }
        .join("\n")
    };
    for method in [
        "method getindex(v::Vector(Float64), i::std.index.Index)::Float64\n    1.0\nend",
        "method getindex(v::Vector, i::I)::Float64\n    1.0\nend",
        "method getindex(t::Type, m::M)::Float64\n    1.0\nend",
        "method getindex(T<:Real, m::M)::Float64\n    1.0\nend",
        "method getindex({A::Type}, m::M, k::Int64)::Float64\n    1.0\nend",
        "method getindex(a::Matrix(Float64), i::I, j::I)::Float64\n    1.0\nend",
        "method getindex(a::Matrix, i::Int64, j::I)::Float64\n    1.0\nend",
        "method getindex(a::Matrix, i::I, j::UInt64)::Float64\n    1.0\nend",
    ] {
        let e = refused(method);
        assert!(e.contains("would never be reached"), "{method}: {e}");
    }
    let length = "method length(v::Vector(Float64))::Int64\n    0\nend";
    assert!(refused(length).contains("is built in"));
    let size = "method size(a::Matrix(Float64), d::Int64)::Int64\n    0\nend";
    assert!(refused(size).contains("is built in"));
    for method in [
        "method getindex(m::M, i::std.index.Index)::Float64\n    match m :: M\n        M(xs) => xs[i]\n    end\nend",
        "method getindex(v::Vector(Float64), m::M)::Float64\n    1.0\nend",
        "method getindex(v::Vector(Float64), i::std.index.Index, m::M)::Float64\n    1.0\nend",
        "method getindex(m::M, t::Type)::Float64\n    1.0\nend",
        "method getindex(a::Matrix(Float64), i::I)::Float64\n    1.0\nend",
        "method getindex(v::Vector(Float64), i::I, j::I)::Float64\n    1.0\nend",
        "method getindex(a::Matrix(Float64), i::I, m::M)::Float64\n    1.0\nend",
        "method size(m::M, d::Int64)::Int64\n    d\nend",
    ] {
        assert_eq!(refused(method), "", "{method}");
    }
}
