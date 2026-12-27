//! The checker against the interpreter: a program made to fit is typed, runs,
//! and its value has the declared type. A damaged one that is still called
//! typed does not stop on a type mismatch.

mod common;

use common::program;
use proptest::prelude::*;
use sophialang_eval::{EvalError, Limits, Records, eval};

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

const Ints::Type = List(Int64)

function Same(A::Type)::Type
    A
end

function Pick(b::Bool, A::Type, B::Type)::Type
    match b :: Bool
        false => A
        true => B
    end
end

function twice({A::Type}, f::A --> A, x::A)::A
    f(f(x))
end

function add(a::Nat, b::Nat)::Nat
    match a :: Nat
        zero => b
        succ(k) => Nat.succ(add(k, b))
    end
end

function join({A::Type}, xs::List(A), ys::List(A))::List(A)
    match xs :: List
        nil(_) => ys
        cons(_, x, r) => List.cons(A, x, join(A, r, ys))
    end
end
";

#[derive(Debug, Clone, PartialEq)]
enum Ty {
    Int,
    Float,
    Bool,
    Nat,
    Option(Box<Ty>),
    List(Box<Ty>),
    Fun(Box<Ty>, Box<Ty>),
}

impl Ty {
    fn text(&self) -> String {
        match self {
            Ty::Int => "Int64".into(),
            Ty::Float => "Float64".into(),
            Ty::Bool => "Bool".into(),
            Ty::Nat => "Nat".into(),
            Ty::Option(t) => format!("Option({})", t.text()),
            Ty::List(t) => format!("List({})", t.text()),
            Ty::Fun(a, b) => format!("({} --> {})", a.text(), b.text()),
        }
    }

    /// The type written in a longer way, which needs computing.
    fn long(&self, g: &mut Gen) -> String {
        let t = match self {
            Ty::Option(t) => format!("Option({})", t.long(g)),
            Ty::List(t) if **t == Ty::Int && g.below(2) == 0 => "Ints".into(),
            Ty::List(t) => format!("List({})", t.long(g)),
            Ty::Fun(a, b) => format!("({} --> {})", a.long(g), b.long(g)),
            _ => self.text(),
        };
        match g.below(6) {
            0 => format!("Same({t})"),
            1 => format!("Pick(false, {t}, Float64)"),
            2 => format!("Pick(true, Nat, {t})"),
            _ => t,
        }
    }

    fn is_data(&self) -> bool {
        match self {
            Ty::Fun(..) => false,
            Ty::Option(t) | Ty::List(t) => t.is_data(),
            _ => true,
        }
    }
}

struct Gen {
    seed: u64,
    vars: Vec<(String, Ty)>,
    fresh: usize,
    /// Expressions until one of another type, a lost argument or a lost case.
    damage: Option<u32>,
    damaged: bool,
}

impl Gen {
    fn below(&mut self, n: u64) -> u64 {
        // splitmix64
        self.seed = self.seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    fn hit(&mut self) -> bool {
        match &mut self.damage {
            Some(0) if !self.damaged => {
                self.damaged = true;
                true
            }
            Some(n) => {
                *n = n.saturating_sub(1);
                false
            }
            None => false,
        }
    }

    fn ty(&mut self, depth: u32) -> Ty {
        match self.below(if depth == 0 { 4 } else { 7 }) {
            0 => Ty::Int,
            1 => Ty::Float,
            2 => Ty::Bool,
            3 => Ty::Nat,
            4 => Ty::Option(Box::new(self.ty(depth - 1))),
            5 => Ty::List(Box::new(self.ty(depth - 1))),
            _ => Ty::Fun(Box::new(self.ty(depth - 1)), Box::new(self.ty(depth - 1))),
        }
    }

    fn name(&mut self) -> String {
        self.fresh += 1;
        format!("v{}", self.fresh)
    }

    fn under(&mut self, bound: Vec<(String, Ty)>, ty: &Ty, depth: u32) -> String {
        let n = self.vars.len();
        self.vars.extend(bound);
        let e = self.expr(ty, depth);
        self.vars.truncate(n);
        e
    }

    fn expr(&mut self, ty: &Ty, depth: u32) -> String {
        if self.hit() {
            let other = self.ty(1);
            return self.expr(&other, depth);
        }
        let known: Vec<String> = self
            .vars
            .iter()
            .filter(|(_, t)| t == ty)
            .map(|(n, _)| n.clone())
            .collect();
        if !known.is_empty() && self.below(3) == 0 {
            return known[self.below(known.len() as u64) as usize].clone();
        }
        if depth == 0 {
            return self.value(ty, 0);
        }
        let d = depth - 1;
        match self.below(9) {
            0 => {
                let (n, t) = (self.name(), self.ty(1));
                let v = self.expr(&t, d);
                let body = self.under(vec![(n.clone(), t)], ty, d);
                format!("(let {n} = {v}\n{body}\nend)")
            }
            1 => {
                let c = self.expr(&Ty::Bool, d);
                let (a, b) = (self.expr(ty, d), self.expr(ty, d));
                format!("(match ({c}) :: Bool\nfalse => {a}\ntrue => {b}\nend)")
            }
            2 => {
                let (n, k) = (self.expr(&Ty::Nat, d), self.name());
                let a = self.expr(ty, d);
                let b = self.under(vec![(k.clone(), Ty::Nat)], ty, d);
                let zero = match self.hit() {
                    true => String::new(),
                    false => format!("zero => {a}\n"),
                };
                format!("(match ({n}) :: Nat\n{zero}succ({k}) => {b}\nend)")
            }
            3 => {
                let t = self.ty(1);
                let on = self.expr(&Ty::List(Box::new(t.clone())), d);
                let (x, r) = (self.name(), self.name());
                let a = self.expr(ty, d);
                let bound = vec![(x.clone(), t.clone()), (r.clone(), Ty::List(Box::new(t)))];
                let b = self.under(bound, ty, d);
                format!("(match ({on}) :: List\nnil(_) => {a}\ncons(_, {x}, {r}) => {b}\nend)")
            }
            4 => {
                let t = self.ty(1);
                let f = self.expr(&Ty::Fun(Box::new(t.clone()), Box::new(ty.clone())), d);
                let x = self.expr(&t, d);
                let more = match self.hit() {
                    true => ", 1",
                    false => "",
                };
                format!("(({f})({x}{more}))")
            }
            5 => {
                let f = self.expr(&Ty::Fun(Box::new(ty.clone()), Box::new(ty.clone())), d);
                let x = self.expr(ty, d);
                let t = match self.hit() {
                    true => self.ty(1),
                    false => ty.clone(),
                };
                format!("twice({}, {f}, {x})", t.long(self))
            }
            _ => self.value(ty, depth),
        }
    }

    fn value(&mut self, ty: &Ty, depth: u32) -> String {
        let d = depth.saturating_sub(1);
        let more = depth > 0;
        match ty {
            Ty::Int if more => {
                let op = ["+", "-", "*"][self.below(3) as usize];
                format!("({} {op} {})", self.expr(ty, d), self.expr(ty, d))
            }
            Ty::Int => self.below(100).to_string(),
            Ty::Float if more => {
                let t = [Ty::Int, Ty::Float][self.below(2) as usize].clone();
                format!("({} / {})", self.expr(&t, d), self.expr(&t, d))
            }
            Ty::Float => format!("{}.5", self.below(9)),
            Ty::Bool if more => {
                let mut t = self.ty(1);
                let op = match t {
                    Ty::Int | Ty::Float | Ty::Bool => self.below(6),
                    _ => self.below(2),
                };
                if !t.is_data() {
                    t = Ty::Nat;
                }
                let op = ["==", "!=", "<", "<=", ">", ">="][op as usize];
                format!("({} {op} {})", self.expr(&t, d), self.expr(&t, d))
            }
            Ty::Bool => ["true", "false"][self.below(2) as usize].into(),
            Ty::Nat if more => match self.below(2) {
                0 => format!("Nat.succ({})", self.expr(ty, d)),
                _ => format!("add({}, {})", self.expr(ty, d), self.expr(ty, d)),
            },
            Ty::Nat => "Nat.zero".into(),
            Ty::Option(t) if more => format!("Option.some({}, {})", t.long(self), self.expr(t, d)),
            Ty::Option(t) => format!("Option.none({})", t.long(self)),
            Ty::List(t) if more => match self.below(2) {
                0 => format!(
                    "List.cons({}, {}, {})",
                    t.long(self),
                    self.expr(t, d),
                    self.expr(ty, d)
                ),
                _ => format!(
                    "join({}, {}, {})",
                    t.long(self),
                    self.expr(ty, d),
                    self.expr(ty, d)
                ),
            },
            Ty::List(t) => format!("List.nil({})", t.long(self)),
            Ty::Fun(a, b) => {
                let n = self.name();
                let body = self.under(vec![(n.clone(), (**a).clone())], b, d);
                format!("(({n}::{}) -> {body})", a.long(self))
            }
        }
    }
}

/// A program with a constant `it`, its type, and whether it was damaged.
fn written(seed: u64, damage: Option<u32>) -> (Ty, String, bool) {
    let mut g = Gen {
        seed,
        vars: Vec::new(),
        fresh: 0,
        damage,
        damaged: false,
    };
    let ty = g.ty(2);
    let e = g.expr(&ty, 4);
    (ty, e, g.damaged)
}

fn constant(ty: &Ty, e: &str) -> String {
    format!("{PRELUDE}\nconst it::{} = {e}\n", ty.text())
}

fn run(p: &common::Program) -> Result<String, EvalError> {
    let records = Records::new(&p.records);
    let id = p.records.last().unwrap().id;
    let r = eval(&records, &id, Limits::default());
    r.map(|r| r.text).map_err(|e| e.error)
}

fn is_a_limit(e: &EvalError) -> bool {
    matches!(
        e,
        EvalError::Steps(_) | EvalError::Depth(_) | EvalError::Memory(_)
    )
}

/// Whether a value's text is one of this type.
fn has(ty: &Ty, v: &str) -> bool {
    let inside = |name: &str| v.strip_prefix(name)?.strip_suffix(')');
    match ty {
        Ty::Int => v.parse::<i64>().is_ok(),
        Ty::Float => v.parse::<f64>().is_ok() && v.parse::<i64>().is_err(),
        Ty::Bool => v == "true" || v == "false",
        Ty::Nat => v == "zero" || inside("succ(").is_some_and(|v| has(ty, v)),
        Ty::Option(t) => v == "none" || inside("some(").is_some_and(|v| has(t, v)),
        Ty::List(t) => {
            // The comma outside every parenthesis.
            let mut open = 0;
            let mut comma = |c: char| {
                open += (c == '(') as i32 - (c == ')') as i32;
                c == ',' && open == 0
            };
            let parts = inside("cons(").and_then(|v| v.split_once(&mut comma));
            v == "nil" || parts.is_some_and(|(x, r)| has(t, x) && has(ty, r.trim()))
        }
        Ty::Fun(..) => v == "<function>",
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(400),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn what_fits_is_typed_and_so_is_its_value(seed: u64) {
        let (ty, e, _) = written(seed, None);
        let p = program(&constant(&ty, &e));
        let (_, v) = p.verdicts().pop().unwrap();
        prop_assert!(v.is_typed(), "{}\n{e}\n{v:?}", ty.text());
        let value = match run(&p) {
            Ok(value) => value,
            Err(e) if is_a_limit(&e) => return Ok(()),
            Err(error) => return Err(TestCaseError::fail(format!("{error}\n{e}"))),
        };
        // The value is written as in the source, but for the constructors'
        // types: `shape` says the same of it.
        prop_assert!(has(&ty, &value), "{value} is no {}", ty.text());
    }

    #[test]
    fn what_is_typed_does_not_stop_on_a_mismatch(seed: u64, at in 0u32..40) {
        let (ty, e, damaged) = written(seed, Some(at));
        prop_assume!(damaged);
        let p = program(&constant(&ty, &e));
        let (_, v) = p.verdicts().pop().unwrap();
        if v.is_typed() && let Err(error) = run(&p) {
            prop_assert!(is_a_limit(&error), "{error}\n{}\n{e}", ty.text());
        }
    }
}

/// The random damage above is worth something: most of it is found, and the
/// interpreter stops on some of it.
#[test]
fn damage_is_found() {
    let (mut wrong, mut stopped, mut all) = (0, 0, 0);
    for seed in 0..300 {
        let (ty, e, damaged) = written(seed, Some(seed as u32 % 20));
        if !damaged {
            continue;
        }
        all += 1;
        let p = program(&constant(&ty, &e));
        let (_, v) = p.verdicts().pop().unwrap();
        wrong += !v.wrong.is_empty() as u32;
        stopped += run(&p).is_err_and(|e| !is_a_limit(&e)) as u32;
    }
    println!("{all} damaged: {wrong} wrong, {stopped} stopped the interpreter");
    assert!(wrong * 2 > all && stopped * 20 > all);
}
