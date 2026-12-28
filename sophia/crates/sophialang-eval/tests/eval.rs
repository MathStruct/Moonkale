//! What programs give, against the values expected by hand or by Rust.

use std::collections::HashMap;

use proptest::prelude::*;
use sophia_hash::{Digest, Record};
use sophialang_core::{Checker, Definition, normalise_batch};
use sophialang_eval::{EvalError, Failure, Limits, Outcome, Records, eval, run_test};
use sophialang_syntax::{EmptyEnv, parse_text};

struct Program {
    records: Records,
    ids: HashMap<String, Digest>,
}

fn program(text: &str) -> Program {
    let (items, _) = parse_text(&EmptyEnv, "", text, Default::default())
        .unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    let records: Vec<Record> = normalise_batch(&defs, &mut Default::default()).unwrap();
    let ids: HashMap<String, Digest> = items
        .iter()
        .zip(&records)
        .map(|(i, r)| (i.name().to_string(), r.id))
        .collect();
    Program {
        records: Records::new(&records)
            .with_names(ids.iter().map(|(n, id)| (*id, n.clone())).collect()),
        ids,
    }
}

impl Program {
    fn run(&self, name: &str, limits: Limits) -> Result<String, Failure> {
        eval(&self.records, &self.ids[name], limits).map(|r| r.text)
    }

    fn value(&self, name: &str) -> String {
        self.run(name, Limits::default())
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn error(&self, name: &str) -> EvalError {
        self.run(name, Limits::default()).unwrap_err().error
    }

    fn test(&self, name: &str) -> Result<Outcome, Failure> {
        run_test(&self.records, &self.ids[name], Limits::default())
    }
}

/// The value of one expression, with [`NAT`] at hand.
fn value(ty: &str, e: &str) -> String {
    program(&format!("{NAT}\nconst it::{ty} = {e}\n")).value("it")
}

fn error(ty: &str, e: &str) -> EvalError {
    program(&format!("{NAT}\nconst it::{ty} = {e}\n")).error("it")
}

const NAT: &str = "
data Nat :: Type
    zero :: Nat
    succ :: Nat --> Nat
end

data Pair :: Type --> Type
    pair :: {A::Type} --> A --> A --> Pair(A)
end

data Other :: Type
    this :: Other
    that :: Int64 --> Other
end

function add(a::Nat, b::Nat)::Nat
    match a :: Nat
        zero => b
        succ(k) => Nat.succ(add(k, b))
    end
end

function minus(a::Int64, b::Int64)::Int64
    a - b
end

function first({A::Type}, p::Pair(A))::A
    match p :: Pair
        pair(_, a, b) => a
    end
end

function even(n::Nat)::Bool
    match n :: Nat
        zero => true
        succ(k) => odd(k)
    end
end

function odd(n::Nat)::Bool
    match n :: Nat
        zero => false
        succ(k) => even(k)
    end
end

function count(n::Int64)::Nat
    match n <= 0 :: Bool
        true => Nat.zero
        false => Nat.succ(count(n - 1))
    end
end

function sum_to(n::Int64, done::Int64)::Int64
    match n == 0 :: Bool
        true => done
        false => sum_to(n - 1, done + n)
    end
end
";

#[test]
fn functions_data_and_recursion() {
    assert_eq!(
        value("Nat", "add(Nat.succ(Nat.zero), Nat.succ(Nat.zero))"),
        "succ(succ(zero))"
    );
    assert_eq!(value("Int64", "minus(7, 9)"), "-2", "arguments in order");
    assert_eq!(value("Int64", "first(Int64, Pair.pair(Int64, 4, 5))"), "4");
    assert_eq!(value("Any", "Pair.pair(Int64, 4, 5)"), "pair(4, 5)");
    assert_eq!(value("Bool", "even(count(6))"), "true");
    assert_eq!(value("Int64", "minus(9)(2)"), "7", "one argument at a time");
    assert_eq!(value("Any", "minus(9)"), "<function>");
    assert_eq!(value("Any", "Nat.succ"), "<function>");
    assert_eq!(value("Any", "Pair(Nat)"), "Pair(Nat)");
}

#[test]
fn operators_mean_what_julia_means() {
    for (e, v) in [
        ("9223372036854775807 + 1", "-9223372036854775808"),
        ("7 / 2", "3.5"),
        ("1.0 / 0.0", "inf"),
        ("(0.0 / 0.0) == (0.0 / 0.0)", "false"),
        ("(0.0 / 0.0) != (0.0 / 0.0)", "true"),
        ("(0.0 / 0.0) <= 1.0", "false"),
        ("0.0 == (0.0 * (0.0 - 1.0))", "true"),
        (
            "0x0000000000000001 - 0x0000000000000002",
            "0xffffffffffffffff",
        ),
        ("\"ab\" < \"b\"", "true"),
        ("false < true", "true"),
        ("Nat.succ(Nat.zero) == Nat.zero", "false"),
        ("Pair.pair(Int64, 1, 2) == Pair.pair(Int64, 1, 2)", "true"),
        (
            "Pair.pair(Float64, 0.0 / 0.0, 1.0) == Pair.pair(Float64, 0.0 / 0.0, 1.0)",
            "false",
        ),
    ] {
        assert_eq!(value("Any", e), v, "{e}");
    }
}

#[test]
fn what_cannot_run_says_why() {
    assert_eq!(error("Any", "?(Int64)"), EvalError::Hole);
    assert_eq!(
        error("Any", "math.sqrt(2.0)"),
        EvalError::Unresolved("math.sqrt".into())
    );
    assert_eq!(
        error("Any", "1 + 1.0"),
        EvalError::Operands {
            op: "+",
            operands: "1 and 1.0".into()
        }
    );
    assert!(matches!(
        error("Any", "Nat.zero == Other.this"),
        EvalError::Operands { .. }
    ));
    assert!(matches!(
        error("Any", "add == add"),
        EvalError::Operands { .. }
    ));
    assert!(matches!(error("Any", "1(2)"), EvalError::NotAFunction(_)));
    assert!(matches!(
        error("Any", "Nat.zero(Nat.zero)"),
        EvalError::NotAFunction(_)
    ));
    // A built-in function for other than its own operands is its methods.
    assert!(matches!(
        error("Any", "length(\"a\")"),
        EvalError::NoGeneric(_)
    ));
    assert!(matches!(
        error("Any", "@prim(load_int64)(1)"),
        EvalError::NotYet(_)
    ));
    assert_eq!(error("Any", "even(Other.this)"), EvalError::OtherType);
    assert!(matches!(
        error("Any", "even(3)"),
        EvalError::NotMatchable(_)
    ));
    let p = program(&format!(
        "{NAT}
const itself::Int64 = itself + 1
postulate axiom :: Int64
const uses_axiom::Int64 = axiom + 1
function partly(n::Nat)::Bool
    match n :: Nat
        zero => true
    end
end
const falls_through::Bool = partly(Nat.succ(Nat.zero))
function wrong({{A::Type}}, x::Int64)::Bool
    A == x
end
const uses_erased::Bool = wrong(Int64, 1)
const skips_erased::Int64 = minus(1, first(Int64, Pair.pair(?(Type), 1, 2)))
"
    ));
    assert!(matches!(p.error("itself"), EvalError::SelfReference(_)));
    assert_eq!(p.error("uses_axiom"), EvalError::NoValue("postulate"));
    let f = p.run("falls_through", Limits::default()).unwrap_err();
    assert_eq!(f.error, EvalError::NoCase("succ".into()));
    assert_eq!(f.at, Some(p.ids["partly"]), "the function, not its caller");
    assert_eq!(p.error("uses_erased"), EvalError::Erased);
    assert_eq!(
        p.value("skips_erased"),
        "0",
        "an erased argument never runs"
    );
}

#[test]
fn tests_pass_fail_or_break() {
    let p = program(&format!(
        "{NAT}
test good = add(Nat.zero, Nat.zero) == Nat.zero
test bad = add(Nat.zero, Nat.succ(Nat.zero)) == Nat.zero
test plain = false
test no_bool = 3
"
    ));
    assert!(matches!(p.test("good"), Ok(Outcome::Passed { .. })));
    let sides = Some(("succ(zero)".to_string(), "zero".to_string()));
    assert_eq!(p.test("bad"), Ok(Outcome::Failed { sides }));
    assert_eq!(p.test("plain"), Ok(Outcome::Failed { sides: None }));
    assert_eq!(
        p.test("no_bool").unwrap_err().error,
        EvalError::NotABool("3".into())
    );
    assert_eq!(p.test("good"), p.test("good"), "the same steps every time");
}

/// Stored results depend on the interpreter's version (B-128). If this fails
/// on purpose, raise `VERSION`.
#[test]
fn the_version_stands_for_the_steps() {
    let p = program(&format!(
        "{NAT}\nconst it::Bool = even(add(count(5), count(4)))\n"
    ));
    let r = eval(&p.records, &p.ids["it"], Limits::default()).unwrap();
    assert_eq!((sophialang_eval::VERSION, r.steps), ("10", 476));
}

/// Deep recursion, deep values and deep terms, on a small thread stack.
#[test]
fn any_depth_on_a_small_stack() {
    let run = || {
        let deep = "(".repeat(20_000) + "1" + &" + 1)".repeat(20_000);
        let p = program(&format!(
            "{NAT}
const deep_value::Bool = even(add(count(100000), count(100000)))
const deep_equal::Bool = count(100000) == count(100000)
const long_loop::Int64 = sum_to(100000, 0)
const deep_term::Int64 = {deep}
"
        ));
        assert_eq!(p.value("deep_value"), "true");
        assert_eq!(p.value("deep_equal"), "true");
        assert_eq!(p.value("deep_term"), "20001");
        // A tail call needs no depth.
        let shallow = Limits {
            depth: 10,
            ..Limits::default()
        };
        assert_eq!(p.run("long_loop", shallow).unwrap(), "5000050000");
    };
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(run)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn every_bound_holds() {
    let p = program(&format!(
        "{NAT}
function forever(n::Int64)::Int64
    forever(n)
end
function deeper(n::Int64)::Int64
    1 + deeper(n)
end
const loops::Int64 = forever(1)
const recurses::Int64 = deeper(1)
"
    ));
    let limits = Limits {
        steps: 100_000,
        depth: 1_000,
        values: 1_000_000,
    };
    let e = |name, limits| p.run(name, limits).unwrap_err().error;
    assert_eq!(e("loops", limits), EvalError::Steps(100_000));
    assert_eq!(e("recurses", limits), EvalError::Depth(1_000));
    let few = Limits {
        values: 1_000,
        ..limits
    };
    assert_eq!(e("loops", few), EvalError::Memory(1_000));
}

/// An expression over `Int64`, as text and with the value Rust gives it.
#[derive(Debug, Clone)]
enum E {
    Lit(i32),
    Var(usize),
    Op(char, Box<E>, Box<E>),
    /// Binds a variable: by `let`, a function, or a field of a pair.
    Bind(u8, Box<E>, Box<E>),
    If(Box<E>, Box<E>, Box<E>, Box<E>),
}

impl E {
    fn text(&self, depth: usize) -> String {
        match self {
            E::Lit(x) => format!("({x})"),
            E::Var(i) if depth > 0 => format!("v{}", i % depth),
            E::Var(_) => "0".into(),
            E::Op(o, a, b) => format!("({} {o} {})", a.text(depth), b.text(depth)),
            E::Bind(how, a, b) => {
                let (a, b) = (a.text(depth), b.text(depth + 1));
                match how % 3 {
                    0 => format!("(let v{depth} = {a}\n{b}\nend)"),
                    1 => format!("((v{depth}::Int64) -> {b})({a})"),
                    _ => format!(
                        "(match Pair.pair(Int64, 0, {a}) :: Pair\npair(_, _, v{depth}) => {b}\nend)"
                    ),
                }
            }
            E::If(a, b, t, f) => format!(
                "(match {} < {} :: Bool\nfalse => {}\ntrue => {}\nend)",
                a.text(depth),
                b.text(depth),
                f.text(depth),
                t.text(depth)
            ),
        }
    }

    fn value(&self, vars: &mut Vec<i64>) -> i64 {
        match self {
            E::Lit(x) => *x as i64,
            E::Var(i) if !vars.is_empty() => vars[i % vars.len()],
            E::Var(_) => 0,
            E::Op(o, a, b) => {
                let (a, b) = (a.value(vars), b.value(vars));
                match o {
                    '+' => a.wrapping_add(b),
                    '-' => a.wrapping_sub(b),
                    _ => a.wrapping_mul(b),
                }
            }
            E::Bind(_, a, b) => {
                let a = a.value(vars);
                vars.push(a);
                let v = b.value(vars);
                vars.pop();
                v
            }
            E::If(a, b, t, f) => {
                if a.value(vars) < b.value(vars) {
                    t.value(vars)
                } else {
                    f.value(vars)
                }
            }
        }
    }
}

fn arb() -> impl Strategy<Value = E> {
    let leaf = prop_oneof![any::<i32>().prop_map(E::Lit), (0usize..6).prop_map(E::Var)];
    leaf.prop_recursive(6, 60, 4, |e| {
        let b = e.clone().prop_map(Box::new);
        let op = prop_oneof![Just('+'), Just('-'), Just('*')];
        prop_oneof![
            (op, b.clone(), b.clone()).prop_map(|(o, x, y)| E::Op(o, x, y)),
            (any::<u8>(), b.clone(), b.clone()).prop_map(|(h, x, y)| E::Bind(h, x, y)),
            (b.clone(), b.clone(), b.clone(), b).prop_map(|(x, y, t, f)| E::If(x, y, t, f)),
        ]
    })
}

proptest! {
    #[test]
    fn random_programs_give_what_rust_gives(e in arb()) {
        let expected = e.value(&mut Vec::new()).to_string();
        let p = program(&format!("{NAT}\nconst it::Int64 = {}\n", e.text(0)));
        prop_assert_eq!(p.value("it"), expected);
        // What runs is well-formed.
        let mut checker = Checker::new(&p.records);
        for id in p.ids.values() {
            prop_assert_eq!(checker.check(id), []);
        }
    }
}
