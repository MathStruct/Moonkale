//! The machine: strict, left to right, with its own stack. Values live in
//! tables that are dropped as a whole, so no depth overflows the thread's
//! stack. See `sophialang_eval.md`.

use std::cmp::Ordering;
use std::collections::HashMap;

use sophia_hash::Digest;
use sophialang_core::{Lit, Term};

use crate::code::{Code, Constructor, Global, Matched, Node, NodeId};
use crate::ops::Op;
use crate::{Definitions, EvalError, Failure};

/// Bounds of one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub steps: u64,
    /// Results waited for at one time: the depth of recursion that is not a
    /// tail call.
    pub depth: usize,
    /// Values made in one run. None is freed before the end.
    pub values: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            steps: 10_000_000,
            depth: 1_000_000,
            values: 5_000_000,
        }
    }
}

/// A value while the machine runs. The numbers are indices into its tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    Int64(i64),
    UInt64(u64),
    /// By its bits.
    Float64(u64),
    Bool(bool),
    Char(char),
    #[doc(hidden)]
    String(u32),
    #[doc(hidden)]
    Data(u32),
    #[doc(hidden)]
    Closure(u32),
    #[doc(hidden)]
    Partial(u32),
    /// A type: nothing of it is left at run time.
    Type,
    /// An argument that is not computed (usage 0).
    Erased,
}

/// A finished run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The value as text: `succ(zero)`, `-3`, `<function>`.
    pub text: String,
    pub steps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Passed {
        steps: u64,
    },
    /// The test gave `false`. `sides` are the operands when the test's
    /// outermost operation is a comparison.
    Failed {
        sides: Option<(String, String)>,
    },
}

/// Evaluates the definition `id`: a constant's value, or a function.
pub fn eval(defs: &dyn Definitions, id: &Digest, limits: Limits) -> Result<Run, Failure> {
    let mut m = Machine::new(defs, limits);
    let v = m.start(id)?;
    Ok(Run {
        text: m.show(v),
        steps: m.steps,
    })
}

/// Runs a `test` definition. Each test starts from nothing, so its steps do
/// not depend on what ran before.
pub fn run_test(defs: &dyn Definitions, id: &Digest, limits: Limits) -> Result<Outcome, Failure> {
    let mut m = Machine::new(defs, limits);
    match m.start(id)? {
        Value::Bool(true) => Ok(Outcome::Passed { steps: m.steps }),
        Value::Bool(false) => Ok(Outcome::Failed {
            sides: m.compared.map(|(a, b)| (m.show(a), m.show(b))),
        }),
        v => Err(Failure {
            error: EvalError::NotABool(m.show(v)),
            at: Some(*id),
        }),
    }
}

/// An environment: an index into `Machine::envs`, or `NIL`.
type Env = u32;
const NIL: Env = u32::MAX;
/// The longest text of a value.
const SHOWN: usize = 200;

/// What waits for a result.
enum Frame {
    /// A function; its arguments from `next` on are still to come.
    Args {
        app: NodeId,
        next: usize,
        env: Env,
    },
    /// An argument for this function.
    Apply {
        f: Value,
    },
    Let {
        body: NodeId,
        env: Env,
    },
    Match {
        node: NodeId,
        env: Env,
    },
    Constant(Digest),
}

/// What a partial application waits to become.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    /// An index into `Machine::constructors`.
    Con(u32),
    Op(Op),
}

struct Partial {
    head: Head,
    count: usize,
    /// The arguments so far, last first, as an environment.
    args: Env,
}

struct Machine<'d> {
    defs: &'d dyn Definitions,
    limits: Limits,
    steps: u64,
    code: Code,
    globals: HashMap<Digest, Global>,
    /// Computed constants; `None` while one is being computed.
    constants: HashMap<Digest, Option<Value>>,
    constructors: Vec<(Digest, u32, Constructor)>,
    constructor_ids: HashMap<(Digest, u32), u32>,
    envs: Vec<(Value, Env)>,
    closures: Vec<(NodeId, Env)>,
    partials: Vec<Partial>,
    /// (constructor, first field, number of fields)
    data: Vec<(u32, u32, u32)>,
    fields: Vec<Value>,
    stack: Vec<Frame>,
    /// The node that ran last, for a failure's place.
    at: NodeId,
    /// The operands of a comparison whose result is the whole result.
    compared: Option<(Value, Value)>,
}

type R<T> = Result<T, EvalError>;

enum State {
    Eval(NodeId, Env),
    Return(Value),
}

impl<'d> Machine<'d> {
    fn new(defs: &'d dyn Definitions, limits: Limits) -> Self {
        Machine {
            defs,
            limits,
            steps: 0,
            code: Code::default(),
            globals: HashMap::new(),
            constants: HashMap::new(),
            constructors: Vec::new(),
            constructor_ids: HashMap::new(),
            envs: Vec::new(),
            closures: Vec::new(),
            partials: Vec::new(),
            data: Vec::new(),
            fields: Vec::new(),
            stack: Vec::new(),
            at: 0,
            compared: None,
        }
    }

    fn start(&mut self, id: &Digest) -> Result<Value, Failure> {
        let root = self.code.compile(&Term::Ref(*id), &[]);
        self.run(root).map_err(|error| Failure {
            at: self.code.owner(self.at).or(Some(*id)),
            error,
        })
    }

    fn run(&mut self, root: NodeId) -> R<Value> {
        let mut state = State::Eval(root, NIL);
        loop {
            self.tick(1)?;
            state = match state {
                State::Eval(node, env) => {
                    self.at = node;
                    self.eval(node, env)?
                }
                State::Return(v) => match self.stack.pop() {
                    Some(frame) => self.resume(frame, v)?,
                    None => return Ok(v),
                },
            };
        }
    }

    fn tick(&mut self, n: usize) -> R<()> {
        self.steps += n as u64;
        if self.steps > self.limits.steps {
            return Err(EvalError::Steps(self.limits.steps));
        }
        Ok(())
    }

    fn push(&mut self, f: Frame) -> R<()> {
        if self.stack.len() >= self.limits.depth {
            return Err(EvalError::Depth(self.limits.depth));
        }
        self.stack.push(f);
        Ok(())
    }

    /// Checks that a table may grow by `n`, and gives the next index.
    fn grow(&self, len: usize, n: usize) -> R<u32> {
        let made = self.envs.len() + self.closures.len() + self.partials.len() + self.fields.len();
        if made + self.data.len() + n > self.limits.values {
            return Err(EvalError::Memory(self.limits.values));
        }
        // `NIL` stays free, whatever the limit is.
        u32::try_from(len + n)
            .map_err(|_| EvalError::Memory(self.limits.values))
            .map(|_| len as u32)
    }

    fn bind(&mut self, env: Env, v: Value) -> R<Env> {
        let i = self.grow(self.envs.len(), 1)?;
        self.envs.push((v, env));
        Ok(i)
    }

    fn eval(&mut self, node: NodeId, env: Env) -> R<State> {
        Ok(State::Return(match &self.code.nodes[node as usize] {
            Node::Var(i) => self.var(env, *i)?,
            Node::Global(d) => {
                let d = *d;
                return self.global(d);
            }
            Node::Con { ty, index } => {
                let (ty, index) = (*ty, *index);
                self.con(ty, index)?
            }
            Node::Op(op) => {
                let head = Head::Op(*op);
                self.partial(head, 0, NIL)?
            }
            Node::Lam { .. } => {
                let i = self.grow(self.closures.len(), 1)?;
                self.closures.push((node, env));
                Value::Closure(i)
            }
            Node::App { head, .. } => {
                let head = *head;
                self.push(Frame::Args {
                    app: node,
                    next: 0,
                    env,
                })?;
                return Ok(State::Eval(head, env));
            }
            Node::Let {
                erased,
                value,
                body,
            } => {
                let (erased, value, body) = (*erased, *value, *body);
                if erased {
                    return Ok(State::Eval(body, self.bind(env, Value::Erased)?));
                }
                self.push(Frame::Let { body, env })?;
                return Ok(State::Eval(value, env));
            }
            Node::Match { scrutinee, .. } => {
                let scrutinee = *scrutinee;
                self.push(Frame::Match { node, env })?;
                return Ok(State::Eval(scrutinee, env));
            }
            Node::Lit(l) => match l {
                Lit::Int64(x) => Value::Int64(*x),
                Lit::UInt64(x) => Value::UInt64(*x),
                Lit::Float64(x) => Value::Float64(*x),
                Lit::Bool(x) => Value::Bool(*x),
                Lit::Char(x) => Value::Char(*x),
                Lit::String(_) => Value::String(node),
            },
            Node::Type => Value::Type,
            Node::Hole => return Err(EvalError::Hole),
            Node::Unresolved(p) => return Err(EvalError::Unresolved(p.clone())),
            Node::NotYet(what) => return Err(EvalError::NotYet(what.clone())),
            Node::Malformed(why) => return Err(EvalError::Malformed(why)),
        }))
    }

    fn resume(&mut self, frame: Frame, v: Value) -> R<State> {
        match frame {
            Frame::Args { app, next, env } => {
                let Node::App { args, .. } = &self.code.nodes[app as usize] else {
                    return Err(EvalError::Malformed("no application"));
                };
                let Some(&arg) = args.get(next) else {
                    return Ok(State::Return(v)); // `f()`
                };
                let last = next + 1 == args.len();
                self.at = app;
                let erased = self.takes_erased(v)?;
                // The last argument leaves no frame, so a tail call does not
                // deepen the stack.
                if !last {
                    self.push(Frame::Args {
                        app,
                        next: next + 1,
                        env,
                    })?;
                }
                if erased {
                    return self.apply(v, Value::Erased);
                }
                self.push(Frame::Apply { f: v })?;
                Ok(State::Eval(arg, env))
            }
            Frame::Apply { f } => self.apply(f, v),
            Frame::Let { body, env } => Ok(State::Eval(body, self.bind(env, v)?)),
            Frame::Match { node, env } => {
                self.at = node;
                self.branch(node, env, v)
            }
            Frame::Constant(d) => {
                self.constants.insert(d, Some(v));
                Ok(State::Return(v))
            }
        }
    }

    fn var(&mut self, mut env: Env, i: u32) -> R<Value> {
        self.tick(i as usize / 16)?;
        for _ in 0..i {
            env = self.envs.get(env as usize).map_or(NIL, |e| e.1);
        }
        match self.envs.get(env as usize) {
            Some((v, _)) => Ok(*v),
            None => Err(EvalError::Malformed("a variable that nothing binds")),
        }
    }

    fn load(&mut self, d: Digest) -> R<&Global> {
        if !self.globals.contains_key(&d) {
            let (def, group) = self.defs.load(&d).ok_or(EvalError::Missing(d))?;
            let g = self.code.global(d, &def, &group);
            self.globals.insert(d, g);
        }
        Ok(&self.globals[&d])
    }

    fn global(&mut self, d: Digest) -> R<State> {
        match self.constants.get(&d) {
            Some(Some(v)) => return Ok(State::Return(*v)),
            Some(None) => return Err(EvalError::SelfReference(d)),
            None => {}
        }
        match self.load(d)? {
            Global::Term(node) => {
                let node = *node;
                self.constants.insert(d, None);
                self.push(Frame::Constant(d))?;
                Ok(State::Eval(node, NIL))
            }
            Global::Data(_) | Global::Type => Ok(State::Return(Value::Type)),
            Global::NoValue(kind) => Err(EvalError::NoValue(kind)),
        }
    }

    fn con(&mut self, ty: Digest, index: u32) -> R<Value> {
        let id = match self.constructor_ids.get(&(ty, index)) {
            Some(id) => *id,
            None => {
                let Global::Data(cs) = self.load(ty)? else {
                    return Err(EvalError::Malformed("a constructor of no data type"));
                };
                let c = cs
                    .get(index as usize)
                    .ok_or(EvalError::Malformed("a constructor that does not exist"))?
                    .clone();
                let id = self.constructors.len() as u32;
                self.constructors.push((ty, index, c));
                self.constructor_ids.insert((ty, index), id);
                id
            }
        };
        self.partial(Head::Con(id), 0, NIL)
    }

    /// The application of `head` to `count` arguments: a value when these
    /// are all it takes.
    fn partial(&mut self, head: Head, count: usize, args: Env) -> R<Value> {
        match head {
            Head::Con(c) if self.constructors[c as usize].2.erased.len() == count => {
                self.tick(count)?;
                let first = self.grow(self.fields.len(), count + 1)?;
                let mut at = args;
                for _ in 0..count {
                    let (v, next) = self.envs[at as usize];
                    self.fields.push(v);
                    at = next;
                }
                self.fields[first as usize..].reverse();
                self.data.push((c, first, count as u32));
                Ok(Value::Data((self.data.len() - 1) as u32))
            }
            Head::Op(op) if count == 2 => {
                let (b, next) = self.envs[args as usize];
                let (a, _) = self.envs[next as usize];
                self.operate(op, a, b)
            }
            _ => {
                let i = self.grow(self.partials.len(), 1)?;
                self.partials.push(Partial { head, count, args });
                Ok(Value::Partial(i))
            }
        }
    }

    /// Whether the next argument of `f` is erased.
    fn takes_erased(&self, f: Value) -> R<bool> {
        Ok(match f {
            Value::Closure(c) => {
                let (lam, _) = self.closures[c as usize];
                matches!(
                    self.code.nodes[lam as usize],
                    Node::Lam { erased: true, .. }
                )
            }
            Value::Partial(p) => {
                let p = &self.partials[p as usize];
                match p.head {
                    Head::Con(c) => self.constructors[c as usize].2.erased[p.count],
                    Head::Op(_) => false,
                }
            }
            // `List(A)`, in a place that computes: still a type.
            Value::Type => true,
            Value::Erased => return Err(EvalError::Erased),
            v => return Err(EvalError::NotAFunction(self.show(v))),
        })
    }

    fn apply(&mut self, f: Value, arg: Value) -> R<State> {
        match f {
            Value::Closure(c) => {
                let (lam, env) = self.closures[c as usize];
                let Node::Lam { body, .. } = self.code.nodes[lam as usize] else {
                    return Err(EvalError::Malformed("no function"));
                };
                Ok(State::Eval(body, self.bind(env, arg)?))
            }
            Value::Partial(p) => {
                let Partial { head, count, args } = self.partials[p as usize];
                let args = self.bind(args, arg)?;
                Ok(State::Return(self.partial(head, count + 1, args)?))
            }
            Value::Type => Ok(State::Return(Value::Type)),
            Value::Erased => Err(EvalError::Erased),
            v => Err(EvalError::NotAFunction(self.show(v))),
        }
    }

    fn branch(&mut self, node: NodeId, mut env: Env, v: Value) -> R<State> {
        let Node::Match { of, cases, .. } = &self.code.nodes[node as usize] else {
            return Err(EvalError::Malformed("no match"));
        };
        let (index, first, count) = match v {
            Value::Bool(b) => match of {
                Matched::Data(_) => return Err(EvalError::OtherType),
                _ => (u32::from(b), 0, 0),
            },
            Value::Data(d) => {
                let (c, first, count) = self.data[d as usize];
                let (ty, index, _) = &self.constructors[c as usize];
                match of {
                    Matched::Unknown => {}
                    Matched::Data(t) if t == ty => {}
                    _ => return Err(EvalError::OtherType),
                }
                (*index, first, count)
            }
            Value::Erased => return Err(EvalError::Erased),
            v => return Err(EvalError::NotMatchable(self.show(v))),
        };
        let Some(case) = cases.iter().find(|c| c.constructor == index).copied() else {
            return Err(EvalError::NoCase(self.head_name(v)));
        };
        if case.fields != count as usize {
            return Err(EvalError::Fields {
                constructor: self.head_name(v),
                expected: count as usize,
                found: case.fields,
            });
        }
        self.tick(count as usize)?;
        for i in first..first + count {
            env = self.bind(env, self.fields[i as usize])?;
        }
        Ok(State::Eval(case.body, env))
    }

    fn operate(&mut self, op: Op, a: Value, b: Value) -> R<Value> {
        if let Some(v) = op.arithmetic(a, b) {
            return Ok(v);
        }
        let order = match op {
            Op::Eq | Op::Ne => self.equal(op, a, b)?.then_some(Ordering::Equal),
            Op::Lt | Op::Le | Op::Gt | Op::Ge => match self.order(a, b) {
                Some(o) => o,
                None => return Err(self.operands(op, a, b)),
            },
            _ => return Err(self.operands(op, a, b)),
        };
        if self.outermost() {
            self.compared = Some((a, b));
        }
        Ok(Value::Bool(op.holds(order)))
    }

    /// Whether only the definition itself waits for the result.
    fn outermost(&self) -> bool {
        self.stack.len() == 1
    }

    fn operands(&self, op: Op, a: Value, b: Value) -> EvalError {
        if a == Value::Erased || b == Value::Erased {
            return EvalError::Erased;
        }
        EvalError::Operands {
            op: op.name(),
            operands: format!("{} and {}", self.show(a), self.show(b)),
        }
    }

    /// The order of two machine values of one type: `None` for other
    /// values, `Some(None)` for a pair with a NaN.
    fn order(&self, a: Value, b: Value) -> Option<Option<Ordering>> {
        Some(match (a, b) {
            (Value::Int64(a), Value::Int64(b)) => Some(a.cmp(&b)),
            (Value::UInt64(a), Value::UInt64(b)) => Some(a.cmp(&b)),
            (Value::Float64(a), Value::Float64(b)) => {
                f64::from_bits(a).partial_cmp(&f64::from_bits(b))
            }
            (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(&b)),
            (Value::Char(a), Value::Char(b)) => Some(a.cmp(&b)),
            (Value::String(a), Value::String(b)) => Some(self.string(a).cmp(self.string(b))),
            _ => return None,
        })
    }

    /// Structural equality. Erased fields do not count.
    fn equal(&mut self, op: Op, a: Value, b: Value) -> R<bool> {
        let mut work = vec![(a, b)];
        while let Some((a, b)) = work.pop() {
            self.tick(1)?;
            let (Value::Data(x), Value::Data(y)) = (a, b) else {
                match self.order(a, b) {
                    Some(Some(Ordering::Equal)) => continue,
                    Some(_) => return Ok(false),
                    None => return Err(self.operands(op, a, b)),
                }
            };
            let (cx, fx, n) = self.data[x as usize];
            let (cy, fy, _) = self.data[y as usize];
            if self.constructors[cx as usize].0 != self.constructors[cy as usize].0 {
                return Err(self.operands(op, a, b));
            }
            if cx != cy {
                return Ok(false);
            }
            self.tick(n as usize)?;
            let erased = &self.constructors[cx as usize].2.erased;
            for i in (0..n as usize).rev().filter(|i| !erased[*i]) {
                let field = |first: u32| self.fields[first as usize + i];
                work.push((field(fx), field(fy)));
            }
        }
        Ok(true)
    }

    fn string(&self, node: u32) -> &str {
        match &self.code.nodes[node as usize] {
            Node::Lit(Lit::String(s)) => s,
            _ => "",
        }
    }

    fn head_name(&self, v: Value) -> String {
        match v {
            Value::Data(d) => {
                let c = self.data[d as usize].0;
                self.constructors[c as usize].2.name.clone()
            }
            v => self.show(v),
        }
    }

    /// A value as text, at most about `SHOWN` characters.
    fn show(&self, v: Value) -> String {
        enum Piece {
            Value(Value),
            Text(&'static str),
        }
        let mut out = String::new();
        let mut work = vec![Piece::Value(v)];
        while let Some(p) = work.pop() {
            if out.chars().count() > SHOWN {
                out = out.chars().take(SHOWN).collect();
                out.push('…');
                break;
            }
            let v = match p {
                Piece::Text(t) => {
                    out.push_str(t);
                    continue;
                }
                Piece::Value(v) => v,
            };
            match v {
                Value::Int64(x) => out.push_str(&x.to_string()),
                Value::UInt64(x) => out.push_str(&format!("{x:#x}")),
                Value::Float64(x) => out.push_str(&format!("{:?}", f64::from_bits(x))),
                Value::Bool(x) => out.push_str(&x.to_string()),
                Value::Char(x) => out.push_str(&format!("{x:?}")),
                Value::String(s) => {
                    let start: String = self.string(s).chars().take(SHOWN).collect();
                    out.push_str(&format!("{start:?}"));
                }
                Value::Closure(_) | Value::Partial(_) => out.push_str("<function>"),
                Value::Type => out.push_str("<type>"),
                Value::Erased => out.push('_'),
                Value::Data(d) => {
                    let (c, first, _) = self.data[d as usize];
                    let c = &self.constructors[c as usize].2;
                    out.push_str(&c.name);
                    let shown: Vec<Value> = (0..c.erased.len())
                        .filter(|i| !c.erased[*i])
                        .take(SHOWN)
                        .map(|i| self.fields[first as usize + i])
                        .collect();
                    if shown.is_empty() {
                        continue;
                    }
                    work.push(Piece::Text(")"));
                    for (i, f) in shown.iter().enumerate().rev() {
                        work.push(Piece::Value(*f));
                        work.push(Piece::Text(if i == 0 { "(" } else { ", " }));
                    }
                }
            }
        }
        out
    }
}
