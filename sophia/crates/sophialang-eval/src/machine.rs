//! The machine: strict, left to right, with its own stack. Values live in
//! tables that are dropped as a whole, so no depth overflows the thread's
//! stack. See `sophialang_eval.md`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use sophia_hash::Digest;
use sophialang_core::methods::Ty;
use sophialang_core::prims::{self, Prim, PrimValue};
use sophialang_core::samples::builtin;
use sophialang_core::well_formed::TYPES;
use sophialang_core::{INDEX_ID, Lit, Term};

use crate::code::{Code, Constructor, Erasure, Global, Matched, Node, NodeId};
use crate::dispatch::{Choice, NoMethods, Refused, Tables, Trace, World};
use crate::ops::Op;
use crate::types::{FUNCTION, Made, TYPE, TypeId, Types, UNKNOWN};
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
    #[doc(hidden)]
    Vector(u32),
    #[doc(hidden)]
    Matrix(u32),
    /// A generic function.
    #[doc(hidden)]
    Generic(u32),
    /// A type.
    #[doc(hidden)]
    Type(u32),
    /// An argument that is not computed (usage 0).
    Erased,
    /// One of which is known that it is a type.
    #[doc(hidden)]
    ErasedType,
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

/// Evaluates the definition `id`: a constant's value, or a function. Without
/// generic functions; [`eval_in`] has them.
pub fn eval(defs: &dyn Definitions, id: &Digest, limits: Limits) -> Result<Run, Failure> {
    eval_in(defs, &NoMethods, id, limits).0
}

/// Evaluates the definition `id` with the methods of `world`, and says what
/// it read apart from content.
pub fn eval_in(
    defs: &dyn Definitions,
    world: &dyn World,
    id: &Digest,
    limits: Limits,
) -> (Result<Run, Failure>, Trace) {
    let mut m = Machine::new(defs, world, limits);
    let run = m.start(id).map(|v| Run {
        text: m.show(v),
        steps: m.steps,
    });
    (run, m.tables.trace)
}

/// Runs a `test` definition. Each test starts from nothing, so its steps do
/// not depend on what ran before. Without generic functions; [`test_in`] has
/// them.
pub fn run_test(defs: &dyn Definitions, id: &Digest, limits: Limits) -> Result<Outcome, Failure> {
    test_in(defs, &NoMethods, id, limits).0
}

/// Runs a `test` definition with the methods of `world`, and says what it
/// read apart from content.
pub fn test_in(
    defs: &dyn Definitions,
    world: &dyn World,
    id: &Digest,
    limits: Limits,
) -> (Result<Outcome, Failure>, Trace) {
    let mut m = Machine::new(defs, world, limits);
    let outcome = m.start(id).and_then(|v| m.outcome(id, v));
    (outcome, m.tables.trace)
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
        app: NodeId,
    },
    /// The arguments of a call of a generic function: from `first` to
    /// before `next` they are in `args`, last first.
    Call {
        /// An index into `Machine::generics`.
        generic: u32,
        app: NodeId,
        first: usize,
        next: usize,
        env: Env,
        args: Env,
    },
    /// The arguments that a method still has to take, first first.
    Supply {
        args: Env,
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
#[derive(Clone, Copy)]
enum Head {
    /// An index into `Machine::constructors`.
    Con(u32),
    Op(Op),
    Prim(&'static Prim),
}

struct Partial {
    head: Head,
    count: usize,
    /// The arguments so far, last first, as an environment.
    args: Env,
    /// The type that it is, if it is one: a struct's name, alone or with all
    /// its type arguments and no field. It can still be called.
    ty: Option<TypeId>,
}

/// A vector or a matrix. Its elements are in `Machine::fields`, those of a
/// matrix column by column.
#[derive(Clone, Copy)]
struct Array {
    element: TypeId,
    first: u32,
    length: u32,
    /// The rows and columns of a matrix. Their product is `length`.
    shape: Option<(i64, i64)>,
}

/// What stands for an argument that is dropped.
fn dropped(e: Erasure) -> Option<Value> {
    match e {
        Erasure::Kept => None,
        Erasure::Type => Some(Value::ErasedType),
        Erasure::Other => Some(Value::Erased),
    }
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
    arrays: Vec<Array>,
    generics: Vec<Digest>,
    types: Types,
    /// What each constructor makes.
    makes: Vec<Made>,
    /// The bounds of each `data`'s own type parameters, by their places.
    data_bounds: HashMap<Digest, Rc<Vec<(usize, Ty)>>>,
    /// The type arguments that were found to be within their bounds: of a
    /// constructor, by its number, or of the type itself.
    within: HashSet<(Digest, Option<u32>, Vec<TypeId>)>,
    stack: Vec<Frame>,
    tables: Tables<'d>,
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
    fn new(defs: &'d dyn Definitions, world: &'d dyn World, limits: Limits) -> Self {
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
            arrays: Vec::new(),
            generics: Vec::new(),
            types: Types::default(),
            makes: Vec::new(),
            data_bounds: HashMap::new(),
            within: HashSet::new(),
            stack: Vec::new(),
            tables: Tables::new(defs, world),
            at: 0,
            compared: None,
        }
    }

    fn outcome(&self, id: &Digest, v: Value) -> Result<Outcome, Failure> {
        match v {
            Value::Bool(true) => Ok(Outcome::Passed { steps: self.steps }),
            Value::Bool(false) => Ok(Outcome::Failed {
                sides: self.compared.map(|(a, b)| (self.show(a), self.show(b))),
            }),
            v => Err(Failure {
                error: EvalError::NotABool(self.show(v)),
                at: Some(*id),
            }),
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
        let made = made + self.data.len() + self.arrays.len() + self.types.size;
        if made + n > self.limits.values {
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
            Node::Nominal(d) => {
                let d = *d;
                self.nominal(d)?
            }
            Node::Prim(p) => {
                let head = Head::Prim(p);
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
                if let Some(v) = dropped(erased) {
                    return Ok(State::Eval(body, self.bind(env, v)?));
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
            Node::BuiltIn(d) => {
                let d = *d;
                Value::Type(self.types.named(d))
            }
            Node::Type => Value::Type(TYPE),
            Node::OtherType => Value::Type(UNKNOWN),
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
                    // `f()`
                    self.at = app;
                    return match v {
                        Value::Generic(g) => self.call(self.generics[g as usize], Vec::new()),
                        Value::Partial(p) => {
                            let Partial {
                                head, count, args, ..
                            } = self.partials[p as usize];
                            Ok(State::Return(self.partial(head, count, args)?))
                        }
                        v => Ok(State::Return(v)),
                    };
                };
                if let Value::Generic(generic) = v {
                    self.push(Frame::Call {
                        generic,
                        app,
                        first: next,
                        next,
                        env,
                        args: NIL,
                    })?;
                    return Ok(State::Eval(arg, env));
                }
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
                if let Some(e) = dropped(erased) {
                    return self.apply(v, e);
                }
                self.push(Frame::Apply { f: v, app })?;
                Ok(State::Eval(arg, env))
            }
            Frame::Apply { f, app } => {
                self.at = app;
                self.apply(f, v)
            }
            Frame::Call {
                generic,
                app,
                first,
                next,
                env,
                args,
            } => {
                let args = self.bind(args, v)?;
                let next = next + 1;
                let Node::App { args: nodes, .. } = &self.code.nodes[app as usize] else {
                    return Err(EvalError::Malformed("no application"));
                };
                if let Some(&arg) = nodes.get(next) {
                    self.push(Frame::Call {
                        generic,
                        app,
                        first,
                        next,
                        env,
                        args,
                    })?;
                    return Ok(State::Eval(arg, env));
                }
                self.at = app;
                let mut given = self.list(args);
                given.reverse();
                self.call(self.generics[generic as usize], given)
            }
            Frame::Supply { args } => {
                if let Value::Generic(g) = v {
                    let given = self.list(args);
                    return self.call(self.generics[g as usize], given);
                }
                let (arg, rest) = self.envs[args as usize];
                let erased = self.takes_erased(v)?;
                if rest != NIL {
                    self.push(Frame::Supply { args: rest })?;
                }
                self.apply(v, dropped(erased).unwrap_or(arg))
            }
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
            let found = self.defs.load(&d).or_else(|| {
                let layout = self.defs.declaration(&d)?;
                self.tables.trace.structs.insert(d);
                self.defs.load(&layout)
            });
            let (def, group) = found.ok_or(EvalError::Missing(d))?;
            let g = self.code.global(self.defs, d, &def, &group);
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
            Global::Data(_) | Global::Abstract => {
                Ok(State::Return(Value::Type(self.types.named(d))))
            }
            Global::NoValue(kind) => Err(EvalError::NoValue(kind)),
        }
    }

    /// A struct's name, which is its type and its constructor, or a generic
    /// function.
    fn nominal(&mut self, d: Digest) -> R<Value> {
        if !self.globals.contains_key(&d) && self.defs.declaration(&d).is_none() {
            let known = self.generics.iter().position(|g| *g == d);
            let i = known.unwrap_or_else(|| {
                self.generics.push(d);
                self.generics.len() - 1
            });
            return Ok(Value::Generic(i as u32));
        }
        match self.load(d)? {
            Global::NoValue(kind) => return Err(EvalError::NoValue(kind)),
            Global::Abstract => return Ok(Value::Type(self.types.named(d))),
            _ => {}
        }
        let head = Head::Con(self.constructor(d, 0)?);
        self.unfinished(head, 0, NIL)
    }

    /// `head` applied to `count` arguments, which waits for more.
    fn unfinished(&mut self, head: Head, count: usize, args: Env) -> R<Value> {
        let ty = match head {
            Head::Con(c) => self.struct_type(c, count, args),
            _ => None,
        };
        let i = self.grow(self.partials.len(), 1)?;
        self.partials.push(Partial {
            head,
            count,
            args,
            ty,
        });
        Ok(Value::Partial(i))
    }

    /// The type that a constructor's name with these arguments is.
    fn struct_type(&mut self, c: u32, count: usize, args: Env) -> Option<TypeId> {
        let (id, _, con) = &self.constructors[c as usize];
        let (id, params) = (*id, con.params);
        if !self.tables.trace.structs.contains(&id) || count != 0 && count != params {
            return None;
        }
        if count == 0 {
            return Some(self.types.named(id));
        }
        let given = self.list(args).into_iter().rev();
        let given: Vec<TypeId> = given.map(|v| self.as_type(v).unwrap_or(UNKNOWN)).collect();
        let field = |i: usize| given.get(i).copied().unwrap_or(UNKNOWN);
        Some(self.types.make(&self.makes[c as usize], &field))
    }

    fn con(&mut self, ty: Digest, index: u32) -> R<Value> {
        let id = self.constructor(ty, index)?;
        self.partial(Head::Con(id), 0, NIL)
    }

    fn constructor(&mut self, ty: Digest, index: u32) -> R<u32> {
        Ok(match self.constructor_ids.get(&(ty, index)) {
            Some(id) => *id,
            None => {
                let Global::Data(cs) = self.load(ty)? else {
                    return Err(EvalError::Malformed("a constructor of no data type"));
                };
                let mut c = cs
                    .get(index as usize)
                    .ok_or(EvalError::Malformed("a constructor that does not exist"))?
                    .clone();
                // A struct's is called as the struct.
                if self.tables.trace.structs.contains(&ty)
                    && let Some(name) = self.defs.name(&ty)
                {
                    c.name = name.rsplit('.').next().unwrap_or(&name).to_string();
                }
                let id = self.constructors.len() as u32;
                let made = self.types.made(&c.makes);
                self.makes.push(made);
                self.constructors.push((ty, index, c));
                self.constructor_ids.insert((ty, index), id);
                id
            }
        })
    }

    /// The values of an environment, from the last one bound.
    fn list(&self, mut at: Env) -> Vec<Value> {
        let mut out = Vec::new();
        while let Some((v, next)) = self.envs.get(at as usize) {
            out.push(*v);
            at = *next;
        }
        out
    }

    /// Runs the method of `generic` that takes `args`.
    fn call(&mut self, generic: Digest, args: Vec<Value>) -> R<State> {
        // The number of methods does not count: one that is never reached
        // must not change what a run gives.
        self.tick(args.len())?;
        if let Some(v) = self.built_in(generic, &args)? {
            return Ok(State::Return(v));
        }
        let types = args.iter().map(|v| self.argument(*v)).collect::<R<_>>()?;
        let caller = self.code.owner(self.at);
        let choice = match self.tables.choose(caller, generic, types, &self.types) {
            Ok(c) => c,
            Err(Refused::NoGeneric) => return Err(EvalError::NoGeneric(self.name(generic))),
            Err(Refused::Missing(method)) => {
                let generic = self.name(generic);
                return Err(EvalError::Gone { generic, method });
            }
        };
        let method = match choice {
            Choice::One(m) => m,
            _ => return Err(self.no_method(generic, &args, choice)),
        };
        let mut supply = NIL;
        for v in args.into_iter().rev() {
            supply = self.bind(supply, v)?;
        }
        if supply != NIL {
            self.push(Frame::Supply { args: supply })?;
        }
        self.global(method)
    }

    /// What `vect`, `getindex`, `length`, `size` and `reshape` mean for their
    /// own operands: vectors, matrices, and a type before `[…]`. `None` for
    /// any other, which the methods of the world may take.
    fn built_in(&mut self, function: Digest, args: &[Value]) -> R<Option<Value>> {
        static IDS: LazyLock<[Digest; 5]> =
            LazyLock::new(|| ["vect", "getindex", "length", "size", "reshape"].map(builtin));
        let [vect, getindex, length, size, reshape] = *IDS;
        if function == vect {
            return self.literal(args).map(Some);
        }
        let Some(&first) = args.first() else {
            return Ok(None);
        };
        if function == length {
            let (Some(a), 1) = (self.array(first), args.len()) else {
                return Ok(None);
            };
            return Ok(Some(Value::Int64(i64::from(a.length))));
        }
        if function == size {
            let (Value::Matrix(_), [_, Value::Int64(d)]) = (first, args) else {
                return Ok(None);
            };
            let shape = self.array(first).and_then(|a| a.shape);
            let (rows, columns) = shape.unwrap_or_default();
            return match d {
                1 => Ok(Some(Value::Int64(rows))),
                2 => Ok(Some(Value::Int64(columns))),
                // As in Julia, where a matrix is an array of one layer.
                3.. => Ok(Some(Value::Int64(1))),
                _ => Err(EvalError::Dimension(*d)),
            };
        }
        if function == reshape {
            let (Value::Vector(v), [_, Value::Int64(rows), Value::Int64(columns)]) = (first, args)
            else {
                return Ok(None);
            };
            return self.reshape(v, *rows, *columns).map(Some);
        }
        if function != getindex {
            return Ok(None);
        }
        if let Some(t) = self.as_type(first) {
            return self.typed(t, &args[1..]).map(Some);
        }
        if let (Value::Matrix(m), [_, i, j]) = (first, args) {
            return self.entry(m, *i, *j);
        }
        let (Value::Vector(v), [_, index]) = (first, args) else {
            return Ok(None);
        };
        if matches!(index, Value::Int64(_) | Value::UInt64(_)) {
            return Err(EvalError::NotAnIndex(self.show(*index)));
        }
        let Some(offset) = self.offset(*index) else {
            return Ok(None);
        };
        let Array { first, length, .. } = self.arrays[v as usize];
        match u32::try_from(offset).ok().filter(|i| *i < length) {
            Some(i) => Ok(Some(self.fields[(first + i) as usize])),
            None => Err(EvalError::Bounds {
                position: offset.saturating_add(1),
                length,
            }),
        }
    }

    fn array(&self, v: Value) -> Option<Array> {
        match v {
            Value::Vector(i) | Value::Matrix(i) => Some(self.arrays[i as usize]),
            _ => None,
        }
    }

    /// `m[i, j]`. Each index is checked against its own dimension: `(3, 1)` of
    /// a 2 × 2 matrix is not its third element.
    fn entry(&self, m: u32, i: Value, j: Value) -> R<Option<Value>> {
        let (Some(row), Some(column)) = (self.offset(i), self.offset(j)) else {
            let integer = |v: &Value| matches!(v, Value::Int64(_) | Value::UInt64(_));
            // An integer where a position belongs. Anything else is a method's.
            let all = [i, j]
                .iter()
                .all(|v| integer(v) || self.offset(*v).is_some());
            return match [i, j].into_iter().find(integer) {
                Some(v) if all => Err(EvalError::NotAnIndex(self.show(v))),
                _ => Ok(None),
            };
        };
        let Array { first, shape, .. } = self.arrays[m as usize];
        let (rows, columns) = shape.unwrap_or_default();
        if !(0..rows).contains(&row) || !(0..columns).contains(&column) {
            return Err(EvalError::MatrixBounds {
                row: row.saturating_add(1),
                column: column.saturating_add(1),
                rows,
                columns,
            });
        }
        // Less than `rows * columns`, which is the number of elements.
        let at = first as usize + (column * rows + row) as usize;
        Ok(Some(self.fields[at]))
    }

    /// A matrix of a vector's elements, column by column. No value changes, so
    /// the two share them.
    fn reshape(&mut self, v: u32, rows: i64, columns: i64) -> R<Value> {
        let vector = self.arrays[v as usize];
        let length = vector.length;
        // Julia takes no larger size either, also when the other is zero.
        let sizes = [rows, columns].iter().all(|n| (0..i64::MAX).contains(n));
        if !sizes || rows.checked_mul(columns) != Some(i64::from(length)) {
            return Err(EvalError::Shape {
                length,
                rows,
                columns,
            });
        }
        let i = self.grow(self.arrays.len(), 1)?;
        self.arrays.push(Array {
            shape: Some((rows, columns)),
            ..vector
        });
        Ok(Value::Matrix(i))
    }

    /// The offset that a value of `std.index.Index` holds.
    fn offset(&self, v: Value) -> Option<i64> {
        static INDEX: LazyLock<Option<Digest>> = LazyLock::new(|| INDEX_ID.parse().ok());
        let Value::Data(d) = v else { return None };
        let (c, first, _) = self.data[d as usize];
        if Some(self.constructors[c as usize].0) != *INDEX {
            return None;
        }
        match self.fields.get(first as usize) {
            Some(Value::Int64(k)) => Some(*k),
            _ => None,
        }
    }

    /// `[a, b]`: a vector of the type that all its elements have; `[]` of
    /// `Any`. There is no promotion, so elements of two types are refused.
    fn literal(&mut self, elements: &[Value]) -> R<Value> {
        let mut element = None;
        for &v in elements {
            let t = self.type_of(v)?;
            if !self.types.is_known(t) {
                return Err(EvalError::UnknownElement(self.show(v)));
            }
            match element {
                None => element = Some((t, v)),
                Some((first, _)) if first == t => {}
                Some((_, a)) => {
                    let elements = format!("{} and {}", self.show(a), self.show(v));
                    return Err(EvalError::MixedElements(elements));
                }
            }
        }
        let element = match element {
            Some((t, _)) => t,
            None => self.types.named(builtin("Any")),
        };
        self.vector(element, elements)
    }

    /// `T[a, b]`. The vector says `T`; an element must not show that it is
    /// of another type.
    fn typed(&mut self, element: TypeId, elements: &[Value]) -> R<Value> {
        if !self.types.is_known(element) {
            return Err(EvalError::ElementTypeUnknown);
        }
        // The last type that fits: most elements have one type.
        let mut fits = None;
        for &v in elements {
            let seen = self.type_of(v)?;
            if fits != Some(seen) && !self.tables.fits(seen, element, &self.types) {
                return Err(EvalError::NotAnElement {
                    value: self.show(v),
                    of: self.show(Value::Type(element)),
                });
            }
            fits = Some(seen);
        }
        self.vector(element, elements)
    }

    fn vector(&mut self, element: TypeId, elements: &[Value]) -> R<Value> {
        let first = self.grow(self.fields.len(), elements.len() + 1)?;
        self.fields.extend_from_slice(elements);
        let length = elements.len() as u32;
        self.arrays.push(Array {
            element,
            first,
            length,
            shape: None,
        });
        Ok(Value::Vector((self.arrays.len() - 1) as u32))
    }

    fn no_method(&self, generic: Digest, args: &[Value], choice: Choice) -> EvalError {
        let shown: Vec<String> = args.iter().map(|v| self.show(*v)).collect();
        let call = format!("`{}`({})", self.name(generic), shown.join(", "));
        match choice {
            Choice::Ambiguous(methods) => EvalError::Ambiguous { call, methods },
            Choice::Unseen(method, u) => EvalError::Unseen {
                call,
                method,
                why: u.why,
            },
            Choice::One(_) | Choice::NoMethod => EvalError::NoMethod { call },
        }
    }

    fn name(&self, generic: Digest) -> String {
        let op = Op::ALL.iter().find(|op| builtin(op.name()) == generic);
        op.map(|op| op.name().to_string())
            .or_else(|| self.defs.name(&generic))
            .unwrap_or_else(|| generic.short(12))
    }

    /// What a method is chosen by: the type of a value, and of a type which
    /// one it is.
    fn argument(&mut self, v: Value) -> R<TypeId> {
        let t = self.type_of(v)?;
        if t != TYPE {
            return Ok(t);
        }
        let of = self.as_type(v).unwrap_or(UNKNOWN);
        let t = self.types.itself(of);
        self.grow(0, 0)?;
        Ok(t)
    }

    /// The type of a value, as far as the value says it.
    fn type_of(&mut self, v: Value) -> R<TypeId> {
        static BUILT_IN: LazyLock<[Digest; 6]> =
            LazyLock::new(|| ["Int64", "UInt64", "Float64", "Bool", "Char", "String"].map(builtin));
        let built_in = match v {
            Value::Int64(_) => 0,
            Value::UInt64(_) => 1,
            Value::Float64(_) => 2,
            Value::Bool(_) => 3,
            Value::Char(_) => 4,
            Value::String(_) => 5,
            Value::Vector(a) | Value::Matrix(a) => {
                let Array { element, shape, .. } = self.arrays[a as usize];
                let t = self.types.array(element, shape.is_some());
                self.grow(0, 0)?;
                return Ok(t);
            }
            Value::Data(d) => {
                let (c, first, count) = self.data[d as usize];
                if let Made::Is(t) = self.makes[c as usize] {
                    return Ok(t);
                }
                let given: Vec<TypeId> = (first..first + count)
                    .map(|i| self.as_type(self.fields[i as usize]).unwrap_or(UNKNOWN))
                    .collect();
                let field = |i: usize| given.get(i).copied().unwrap_or(UNKNOWN);
                let t = self.types.make(&self.makes[c as usize], &field);
                self.grow(0, 0)?;
                return Ok(t);
            }
            Value::Partial(p) if self.partials[p as usize].ty.is_some() => return Ok(TYPE),
            Value::Type(_) | Value::ErasedType => return Ok(TYPE),
            Value::Closure(_) | Value::Partial(_) | Value::Generic(_) => return Ok(FUNCTION),
            Value::Erased => return Err(EvalError::Erased),
        };
        Ok(self.types.named(BUILT_IN[built_in]))
    }

    /// The type that a value is.
    fn as_type(&self, v: Value) -> Option<TypeId> {
        match v {
            Value::Type(t) => Some(t),
            Value::ErasedType => Some(UNKNOWN),
            Value::Partial(p) => self.partials[p as usize].ty,
            _ => None,
        }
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
            Head::Prim(p) if p.arguments.len() == count => {
                let mut given = self.list(args);
                given.truncate(count);
                given.reverse();
                self.primitive(p, &given)
            }
            _ => self.unfinished(head, count, args),
        }
    }

    /// Whether the next argument of `f` is erased.
    fn takes_erased(&self, f: Value) -> R<Erasure> {
        Ok(match f {
            Value::Closure(c) => {
                let (lam, _) = self.closures[c as usize];
                match self.code.nodes[lam as usize] {
                    Node::Lam { erased, .. } => erased,
                    _ => Erasure::Kept,
                }
            }
            Value::Partial(p) => {
                let p = &self.partials[p as usize];
                match p.head {
                    // A struct without fields, given one, has none left.
                    Head::Con(c) => match self.constructors[c as usize].2.erased.get(p.count) {
                        Some(e) => *e,
                        None => return Err(EvalError::NotAFunction(self.show(f))),
                    },
                    Head::Op(_) | Head::Prim(_) => Erasure::Kept,
                }
            }
            Value::Type(_) => Erasure::Kept,
            Value::Erased | Value::ErasedType => return Err(EvalError::Erased),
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
                let Partial {
                    head, count, args, ..
                } = self.partials[p as usize];
                let before = args;
                if let Head::Op(op @ (Op::Eq | Op::Ne)) = head
                    && count == 1
                {
                    self.no_own_equality(op, self.envs[args as usize].0, arg)?;
                }
                if let Head::Con(c) = head
                    && !self.constructors[c as usize].2.bounds.is_empty()
                {
                    self.constructor_bound(c, count, args, arg)?;
                }
                let args = self.bind(args, arg)?;
                // Without a field it is still the type: `Tag(Int64)()` makes
                // the value, as `Unit()` does.
                if let Head::Con(c) = head
                    && let con = &self.constructors[c as usize].2
                    && con.params == count + 1
                    && con.erased.len() == con.params
                {
                    return Ok(State::Return(self.unfinished(head, count + 1, args)?));
                }
                match (self.partial(head, count + 1, args), head) {
                    (Err(e @ EvalError::Operands { .. }), Head::Op(op)) => {
                        self.operator_method(op, self.envs[before as usize].0, arg, e)
                    }
                    (made, _) => Ok(State::Return(made?)),
                }
            }
            // `List(A)`, in a place that computes.
            Value::Type(t) => {
                self.data_bound(t, arg)?;
                let arg = self.as_type(arg).unwrap_or(UNKNOWN);
                self.tick(self.types.arguments(t))?;
                let t = self.types.apply(t, arg);
                self.grow(0, 0)?;
                Ok(State::Return(Value::Type(t)))
            }
            Value::Erased | Value::ErasedType => Err(EvalError::Erased),
            v => Err(EvalError::NotAFunction(self.show(v))),
        }
    }

    /// Whether `arg` is within the bound of the constructor's parameter
    /// `count`, after the arguments `before`.
    fn constructor_bound(&mut self, c: u32, count: usize, before: Env, arg: Value) -> R<()> {
        let (of, index, con) = &self.constructors[c as usize];
        let Some((_, bound)) = con.bounds.iter().find(|b| b.0 == count) else {
            return Ok(());
        };
        let (of, index, bound) = (*of, *index, bound.clone());
        let before = self.list(before).into_iter().rev();
        let before = before.map(|v| self.as_type(v).unwrap_or(UNKNOWN)).collect();
        self.check_bound(of, Some(index), before, arg, bound)
    }

    /// The same for one more argument of a `data`, `Ring(Int64)`.
    fn data_bound(&mut self, t: TypeId, arg: Value) -> R<()> {
        let Some((of, before)) = self.types.name(t) else {
            return Ok(());
        };
        let before = before.to_vec();
        let all = match self.data_bounds.get(&of) {
            Some(all) => all.clone(),
            None => {
                let all = Rc::new(self.tables.bounds(&of));
                self.data_bounds.insert(of, all.clone());
                all
            }
        };
        match all.iter().find(|b| b.0 == before.len()) {
            Some((_, bound)) => self.check_bound(of, None, before, arg, bound.clone()),
            None => Ok(()),
        }
    }

    /// A type that is erased, or known in part, is not refused: only the type
    /// checker sees it.
    fn check_bound(
        &mut self,
        of: Digest,
        constructor: Option<u32>,
        mut args: Vec<TypeId>,
        arg: Value,
        bound: Ty,
    ) -> R<()> {
        if arg == Value::Erased {
            return Ok(());
        }
        let known = self.as_type(arg);
        args.push(known.unwrap_or(UNKNOWN));
        let key = (of, constructor, args);
        if known.is_some() && self.within.contains(&key) {
            return Ok(());
        }
        let bound = bound.renamed(&mut |k| match key.2.get(k as usize) {
            Some(t) => self.types.ty(*t),
            None => Ty::Unknown,
        });
        let fits = match known {
            Some(t) => self.tables.within_bound(&self.types.ty(t), &bound),
            None => Some(false),
        };
        if fits != Some(false) {
            self.within.insert(key);
            return Ok(());
        }
        Err(EvalError::OutOfBound {
            given: self.show(arg),
            bound: self.show_bound(&bound),
            of: self.type_name(of),
        })
    }

    fn show_bound(&mut self, bound: &Ty) -> String {
        match self.types.made(bound) {
            Made::Is(t) => self.show(Value::Type(t)),
            _ => "its bound".into(),
        }
    }

    /// `==` on a `data` compares its structure, at any depth. A method of
    /// `==` would have to hold inside other values too, which is not built:
    /// better to stop than to pass over it.
    fn no_own_equality(&mut self, op: Op, a: Value, b: Value) -> R<()> {
        let (Value::Data(_), Value::Data(_)) = (a, b) else {
            return Ok(());
        };
        let types = vec![self.type_of(a)?, self.type_of(b)?];
        let caller = self.code.owner(self.at);
        match self
            .tables
            .choose(caller, builtin(op.name()), types, &self.types)
        {
            Ok(Choice::NoMethod) | Err(Refused::NoGeneric) => Ok(()),
            Ok(_) => Err(EvalError::NotYet(format!("a method of `{}`", op.name()))),
            Err(Refused::Missing(method)) => {
                let generic = op.name().to_string();
                Err(EvalError::Gone { generic, method })
            }
        }
    }

    /// A method of an operator for operands that are not its own, or `error`.
    fn operator_method(&mut self, op: Op, a: Value, b: Value, error: EvalError) -> R<State> {
        let args = vec![a, b];
        match self.call(builtin(op.name()), args) {
            Err(EvalError::NoGeneric(_) | EvalError::NoMethod { .. }) => Err(error),
            other => other,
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
            Value::Erased | Value::ErasedType => return Err(EvalError::Erased),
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

    /// Applies a primitive (`sophialang_core::prims`). Its integers are two
    /// `Int64` or two `UInt64`, and an integer result has the same type.
    fn primitive(&mut self, p: &'static Prim, args: &[Value]) -> R<Value> {
        let unsigned = matches!(args.first(), Some(Value::UInt64(_)));
        let operands: Option<Vec<PrimValue>> = args
            .iter()
            .map(|v| match *v {
                Value::Int64(x) if !unsigned => Some(PrimValue::int(64, x as u64)),
                Value::UInt64(x) if unsigned => Some(PrimValue::int(64, x)),
                Value::Float64(x) => Some(PrimValue::Float64(f64::from_bits(x))),
                _ => None,
            })
            .collect();
        let Some(result) = operands.and_then(|o| prims::apply(p.name, &o)) else {
            if args
                .iter()
                .any(|v| matches!(v, Value::Erased | Value::ErasedType))
            {
                return Err(EvalError::Erased);
            }
            let shown: Vec<String> = args.iter().map(|v| self.show(*v)).collect();
            return Err(EvalError::Operands {
                op: p.name,
                operands: shown.join(" and "),
            });
        };
        Ok(match result {
            PrimValue::Int { bits, .. } if unsigned => Value::UInt64(bits),
            PrimValue::Int { bits, .. } => Value::Int64(bits as i64),
            PrimValue::Float64(x) => Value::Float64(x.to_bits()),
            PrimValue::Bool(b) => {
                if let [x, y] = *args
                    && self.outermost()
                {
                    self.compared = Some((x, y));
                }
                Value::Bool(b)
            }
        })
    }

    /// Whether only the definition itself waits for the result.
    fn outermost(&self) -> bool {
        self.stack.len() == 1
    }

    fn operands(&self, op: Op, a: Value, b: Value) -> EvalError {
        if [a, b]
            .iter()
            .any(|v| matches!(v, Value::Erased | Value::ErasedType))
        {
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
            // Elementwise; arrays of two element types, or a vector and a
            // matrix, cannot be compared.
            if let (Some(x), Some(y)) = (self.array(a), self.array(b)) {
                if x.element != y.element || x.shape.is_some() != y.shape.is_some() {
                    return Err(self.operands(op, a, b));
                }
                if (x.length, x.shape) != (y.length, y.shape) {
                    return Ok(false);
                }
                self.tick(x.length as usize)?;
                for i in (0..x.length).rev() {
                    let at = |first: u32| self.fields[(first + i) as usize];
                    work.push((at(x.first), at(y.first)));
                }
                continue;
            }
            let (Value::Data(x), Value::Data(y)) = (a, b) else {
                match self.order(a, b) {
                    Some(Some(Ordering::Equal)) => continue,
                    Some(_) => return Ok(false),
                    None => match (self.as_type(a), self.as_type(b)) {
                        // Those that a value keeps.
                        (Some(x), Some(y)) if self.types.is_known(x) && self.types.is_known(y) => {
                            if x == y {
                                continue;
                            }
                            return Ok(false);
                        }
                        _ => return Err(self.operands(op, a, b)),
                    },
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
            for i in (0..n as usize)
                .rev()
                .filter(|i| erased[*i] == Erasure::Kept)
            {
                let field = |first: u32| self.fields[first as usize + i];
                work.push((field(fx), field(fy)));
            }
        }
        Ok(true)
    }

    /// The last part of a type's name.
    fn type_name(&self, id: Digest) -> String {
        if let Some(n) = TYPES.iter().find(|n| builtin(n) == id) {
            return n.to_string();
        }
        match self.defs.name(&id) {
            Some(n) => n.rsplit('.').next().unwrap_or(&n).to_string(),
            None => id.short(12),
        }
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
            Type(TypeId),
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
                Piece::Type(t) => {
                    let Some((name, args)) = self.types.name(t) else {
                        out.push_str(if t == TYPE { "Type" } else { "_" });
                        continue;
                    };
                    out.push_str(&self.type_name(name));
                    if !args.is_empty() {
                        work.push(Piece::Text(")"));
                    }
                    for (i, a) in args.iter().enumerate().rev() {
                        work.push(Piece::Type(*a));
                        work.push(Piece::Text(if i == 0 { "(" } else { ", " }));
                    }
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
                Value::Partial(p) if self.partials[p as usize].ty.is_some() => {
                    work.extend(self.partials[p as usize].ty.map(Piece::Type));
                }
                Value::Closure(_) | Value::Partial(_) | Value::Generic(_) => {
                    out.push_str("<function>");
                }
                Value::Type(t) => work.push(Piece::Type(t)),
                Value::Erased | Value::ErasedType => out.push('_'),
                Value::Vector(a) | Value::Matrix(a) => {
                    let Array {
                        element,
                        first,
                        length,
                        shape,
                    } = self.arrays[a as usize];
                    // As it is made, which reads back for every shape.
                    if let Some((rows, columns)) = shape {
                        out.push_str("reshape(");
                        work.push(Piece::Text(")"));
                        work.push(Piece::Value(Value::Int64(columns)));
                        work.push(Piece::Text(", "));
                        work.push(Piece::Value(Value::Int64(rows)));
                        work.push(Piece::Text(", "));
                    }
                    let any = self
                        .types
                        .name(element)
                        .is_some_and(|(n, _)| n == builtin("Any"));
                    work.push(Piece::Text("]"));
                    let shown = (length as usize).min(SHOWN);
                    for i in (0..shown).rev() {
                        work.push(Piece::Value(self.fields[first as usize + i]));
                        if i > 0 {
                            work.push(Piece::Text(", "));
                        }
                    }
                    work.push(Piece::Text("["));
                    // As Julia writes it: `Float64[]`, `Any[1, 2]`.
                    if any || length == 0 {
                        work.push(Piece::Type(element));
                    }
                }
                Value::Data(d) => {
                    let (c, first, _) = self.data[d as usize];
                    let c = &self.constructors[c as usize].2;
                    out.push_str(&c.name);
                    let shown: Vec<Value> = (0..c.erased.len())
                        .filter(|i| c.erased[*i] == Erasure::Kept)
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
