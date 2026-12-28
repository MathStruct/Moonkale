//! The native executor (SPEC-007 §6): semi-naive bottom-up evaluation of a
//! checked query over any [`Relations`]. Base relations are read through
//! its access paths, memoised per run; local relations are hash-indexed
//! on the columns the plan looks them up by. See `eval.md`.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::ir::*;
use crate::plan;
use crate::{Error, Relations, Schema};

type Tuple = Vec<Val>;

/// A monotonic clock for the deadline: the time since some fixed point.
pub type Clock = fn() -> Duration;

/// Memoised lookups of one access path: key value → tuples.
type Memo = HashMap<Val, Rc<Vec<Tuple>>>;

/// Receives each solution of a body; an error stops the join.
type Emit<'e, E> = dyn FnMut(&[Option<Val>]) -> Result<(), E> + 'e;

/// The resource budget of one run (SPEC-007 §6.0). Every limit aborts the
/// run with [`Error::Limit`], except `max_rows`, which truncates.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_rows: usize,
    /// Join steps, in thousands, before the run is aborted.
    pub max_steps_k: u64,
    /// Tuples derived for local predicates (and select rows before
    /// grouping) before the run is aborted. A logical limit, independent of
    /// tuple sizes.
    pub max_derived: u64,
    /// **Estimated** bytes held by the run: derived tuples (their list, set
    /// and index copies), memoised and scanned base tuples, and select rows.
    /// An estimate from value sizes, not an allocator count: it bounds what
    /// the executor keeps, not every temporary.
    pub max_bytes: u64,
    /// Wall-clock time before the run is aborted.
    pub deadline: Option<Duration>,
}

/// How the executor chooses between tuple-at-a-time and set-at-a-time
/// access (B-014). Results never depend on it; only the work does. Tests
/// and benchmarks set it to compare both ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    /// Probes of a negated base literal, on one column set, after which the
    /// executor scans the relation once and probes a hash set of its keys
    /// instead (an anti-join). `0` builds the set on the first probe;
    /// `u64::MAX` never does.
    pub anti_join_after: u64,
    /// Whether `name(p, _)` with a bound `startswith(p, s)` reads only the
    /// names that start with `s` (a range scan) instead of every name.
    pub prefix_paths: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            anti_join_after: 256,
            prefix_paths: true,
        }
    }
}

impl Tuning {
    /// Tuple at a time throughout: the executor before B-014.
    pub const TUPLE_AT_A_TIME: Tuning = Tuning {
        anti_join_after: u64::MAX,
        prefix_paths: false,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_rows: 10_000,
            max_steps_k: 1_000_000,
            max_derived: 5_000_000,
            max_bytes: 1 << 30,
            deadline: Some(Duration::from_secs(30)),
        }
    }
}

/// What a run did, for benchmarks and `explain`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Access-path lookups that reached the backend (memoised ones excluded).
    pub lookups: u64,
    /// Full scans of a base relation.
    pub scans: u64,
    /// Name prefixes read through the prefix access path.
    pub prefix_reads: u64,
    /// Hash sets built for negated base literals (anti-joins).
    pub anti_joins: u64,
    /// Tuples derived for local predicates.
    pub derived: u64,
    /// Semi-naive iterations, summed over strata.
    pub iterations: u64,
    pub steps: u64,
    /// The estimated bytes held at the end (see [`Limits::max_bytes`]).
    pub bytes: u64,
}

/// Estimated heap and inline bytes of one tuple.
pub(crate) fn tuple_bytes(t: &[Val]) -> u64 {
    let heap: usize = t
        .iter()
        .map(|v| if let Val::Text(s) = v { s.len() } else { 0 })
        .sum();
    (std::mem::size_of::<Vec<Val>>() + std::mem::size_of_val(t) + heap) as u64
}

#[derive(Default)]
struct Rel {
    tuples: Vec<Tuple>,
    set: HashSet<Tuple>,
    index: HashMap<Vec<usize>, HashMap<Tuple, Vec<usize>>>,
}

impl Rel {
    fn insert(&mut self, t: Tuple) -> bool {
        if self.set.contains(&t) {
            return false;
        }
        let i = self.tuples.len();
        for (cols, idx) in self.index.iter_mut() {
            idx.entry(cols.iter().map(|&c| t[c].clone()).collect())
                .or_default()
                .push(i);
        }
        self.set.insert(t.clone());
        self.tuples.push(t);
        true
    }

    /// Builds an index on `cols` if missing; returns its estimated bytes.
    fn ensure_index(&mut self, cols: &[usize]) -> u64 {
        if cols.is_empty() || self.index.contains_key(cols) {
            return 0;
        }
        let mut idx: HashMap<Tuple, Vec<usize>> = HashMap::new();
        let mut bytes = 0;
        for (i, t) in self.tuples.iter().enumerate() {
            let key: Tuple = cols.iter().map(|&c| t[c].clone()).collect();
            bytes += tuple_bytes(&key) + 8;
            idx.entry(key).or_default().push(i);
        }
        self.index.insert(cols.to_vec(), idx);
        bytes
    }
}

/// A body literal with the columns bound when it runs.
#[derive(Clone)]
struct Step {
    lit: usize,
    bound_cols: Vec<usize>,
    /// For `name(p, _)`: the bound prefix `s` of a `startswith(p, s)`, read
    /// as a range ([`plan::name_prefix`]).
    prefix: Option<Term>,
    /// For a negated literal: its unbound arguments are distinct variables,
    /// so "some tuple matches" is "the bound columns' key is in the
    /// relation's projection", and an anti-join may answer it.
    anti: bool,
}

fn steps<B: Schema>(
    body: &[Literal<B>],
    order: &[usize],
    vars: u32,
    initially: &[bool],
) -> Vec<Step> {
    let mut bound = initially.to_vec();
    bound.resize(vars as usize, false);
    order
        .iter()
        .map(|&i| {
            let cols = match &body[i] {
                Literal::Pos(a) | Literal::Neg(a) => a
                    .args
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| plan::is_bound(t, &bound))
                    .map(|(c, _)| c)
                    .collect(),
                _ => Vec::new(),
            };
            let anti = match &body[i] {
                Literal::Neg(a) => {
                    let mut free: Vec<&Term> = a
                        .args
                        .iter()
                        .filter(|t| !plan::is_bound(t, &bound))
                        .collect();
                    let n = free.len();
                    free.sort_by_key(|t| match t {
                        Term::Var(v) => *v,
                        _ => u32::MAX,
                    });
                    free.dedup();
                    free.len() == n
                }
                _ => false,
            };
            let prefix = plan::name_prefix(body, i, &bound).cloned();
            plan::bind(&body[i], &mut bound);
            Step {
                lit: i,
                bound_cols: cols,
                prefix,
                anti,
            }
        })
        .collect()
}

/// A negated literal's anti-join state: probes counted so far, or the
/// projection of the relation on the bound columns.
enum Anti {
    Counting(u64),
    Built(Rc<HashSet<Tuple>>),
}

pub struct Exec<'a, R: Relations> {
    facts: &'a R,
    params: &'a [Val],
    limits: Limits,
    tuning: Tuning,
    memo: HashMap<(R::Schema, usize), Memo>,
    full: HashMap<R::Schema, Rc<Vec<Tuple>>>,
    /// Tuples read by prefix, memoised per relation and prefix.
    prefixed: HashMap<R::Schema, HashMap<String, Rc<Vec<Tuple>>>>,
    /// Anti-join state per (relation, bound columns); a short list.
    anti: Vec<(R::Schema, Vec<usize>, Anti)>,
    /// Variables bound by `unify`, undone by `undo` (no allocation per tuple).
    trail: Vec<u32>,
    /// The estimated bytes held, shared with the closures that receive a
    /// join's solutions: base reads in the middle of a join and the tuples
    /// the solutions add are counted against one budget.
    held: Rc<Cell<u64>>,
    /// The clock the deadline is measured by; see [`system_clock`].
    clock: Option<Clock>,
    /// What `clock` read when the run started.
    started: Duration,
    cancel: Option<&'a AtomicBool>,
    pub stats: Stats,
}

/// Adds `n` to the estimated bytes held, failing over `max`.
fn charge(held: &Cell<u64>, n: u64, max: u64) -> Result<(), Error> {
    held.set(held.get().saturating_add(n));
    if held.get() > max {
        return Err(Error::Limit(format!("more than {max} estimated bytes")));
    }
    Ok(())
}

/// A term's value, borrowed: from the environment, the parameters, or the
/// term itself. `None` for an unbound variable.
fn val<'v>(params: &'v [Val], t: &'v Term, env: &'v [Option<Val>]) -> Option<&'v Val> {
    match t {
        Term::Var(v) => env[*v as usize].as_ref(),
        Term::Param(p) => params.get(*p as usize),
        Term::Const(c) => Some(c),
    }
}

/// The clock a run starts with. `wasm32-unknown-unknown` has none in `std`
/// (`Instant::now` panics), so there the deadline is not enforced unless the
/// caller supplies one ([`Exec::with_clock`]); the step and row budgets still
/// bound the work.
#[cfg(not(target_arch = "wasm32"))]
fn system_clock() -> Option<Clock> {
    fn now() -> Duration {
        static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        EPOCH.get_or_init(std::time::Instant::now).elapsed()
    }
    Some(now)
}

#[cfg(target_arch = "wasm32")]
fn system_clock() -> Option<Clock> {
    None
}

impl<'a, R: Relations> Exec<'a, R> {
    pub fn new(facts: &'a R, params: &'a [Val], limits: Limits) -> Self {
        Exec {
            facts,
            params,
            limits,
            tuning: Tuning::default(),
            memo: HashMap::new(),
            full: HashMap::new(),
            prefixed: HashMap::new(),
            anti: Vec::new(),
            trail: Vec::new(),
            held: Rc::new(Cell::new(0)),
            clock: system_clock(),
            started: system_clock().map_or(Duration::ZERO, |c| c()),
            cancel: None,
            stats: Stats::default(),
        }
    }

    /// A run whose deadline is measured by `clock`, from now: for a target
    /// without a clock in `std` (a browser's `performance.now()`).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = Some(clock);
        self.started = clock();
        self
    }

    /// A run with other set-at-a-time choices ([`Tuning`]).
    pub fn with_tuning(mut self, tuning: Tuning) -> Self {
        self.tuning = tuning;
        self
    }

    /// A run that stops with [`Error::Limit`] once `flag` is set, from any
    /// thread.
    pub fn with_cancel(mut self, flag: &'a AtomicBool) -> Self {
        self.cancel = Some(flag);
        self
    }

    /// Adds to the estimated bytes held, failing over budget.
    fn charge(&mut self, n: u64) -> Result<(), Error> {
        charge(&self.held, n, self.limits.max_bytes)?;
        self.stats.bytes = self.held.get();
        Ok(())
    }

    /// Tuples of a base relation whose column `col` equals `key`.
    fn lookup(&mut self, b: R::Schema, col: usize, key: &Val) -> Result<Rc<Vec<Tuple>>, R::Error> {
        if let Some(r) = self.memo.get(&(b, col)).and_then(|m| m.get(key)) {
            return Ok(r.clone());
        }
        self.stats.lookups += 1;
        let out = Rc::new(self.facts.probe(b, col, key)?);
        self.charge(out.iter().map(|t| tuple_bytes(t)).sum::<u64>() + 64)?;
        self.memo
            .entry((b, col))
            .or_default()
            .insert(key.clone(), out.clone());
        Ok(out)
    }

    /// The tuples of `b` whose prefix column starts with `prefix`, read as a
    /// range ([`Relations::prefix`]). Memoised per prefix.
    fn with_prefix(&mut self, b: R::Schema, prefix: &Val) -> Result<Rc<Vec<Tuple>>, R::Error> {
        let Val::Text(p) = prefix else {
            return Ok(Rc::new(Vec::new()));
        };
        if let Some(r) = self.prefixed.get(&b).and_then(|m| m.get(p)) {
            return Ok(r.clone());
        }
        self.stats.prefix_reads += 1;
        let out = Rc::new(self.facts.prefix(b, p)?);
        self.charge(out.iter().map(|t| tuple_bytes(t)).sum::<u64>() + 64)?;
        self.prefixed
            .entry(b)
            .or_default()
            .insert(p.clone(), out.clone());
        Ok(out)
    }

    /// The anti-join set for a negated base literal on `cols`, once
    /// [`Tuning::anti_join_after`] probes have been made; `None` before.
    fn anti_set(
        &mut self,
        b: R::Schema,
        cols: &[usize],
    ) -> Result<Option<Rc<HashSet<Tuple>>>, R::Error> {
        let i = match self.anti.iter().position(|(x, c, _)| *x == b && c == cols) {
            Some(i) => i,
            None => {
                self.anti.push((b, cols.to_vec(), Anti::Counting(0)));
                self.anti.len() - 1
            }
        };
        let probes = match &mut self.anti[i].2 {
            Anti::Built(s) => return Ok(Some(s.clone())),
            Anti::Counting(n) => {
                *n += 1;
                *n
            }
        };
        if probes <= self.tuning.anti_join_after {
            return Ok(None);
        }
        let all = self.scan(b)?;
        let set: HashSet<Tuple> = all
            .iter()
            .map(|t| cols.iter().map(|&c| t[c].clone()).collect())
            .collect();
        self.charge(set.iter().map(|k| tuple_bytes(k)).sum::<u64>())?;
        self.stats.anti_joins += 1;
        let set = Rc::new(set);
        self.anti[i].2 = Anti::Built(set.clone());
        Ok(Some(set))
    }

    /// Every tuple of a base relation.
    fn scan(&mut self, b: R::Schema) -> Result<Rc<Vec<Tuple>>, R::Error> {
        if let Some(r) = self.full.get(&b) {
            return Ok(r.clone());
        }
        self.stats.scans += 1;
        let out = Rc::new(self.facts.scan(b)?);
        self.charge(out.iter().map(|t| tuple_bytes(t)).sum())?;
        self.full.insert(b, out.clone());
        Ok(out)
    }

    /// Matches `args` against a tuple, binding unbound variables and
    /// recording them on the trail. On a mismatch it undoes its own
    /// bindings and returns `false`; on a match the caller undoes them with
    /// [`Exec::undo`] from the trail length before the call.
    fn unify(&mut self, args: &[Term], t: &[Val], env: &mut [Option<Val>]) -> bool {
        let mark = self.trail.len();
        for (a, v) in args.iter().zip(t) {
            let ok = match a {
                Term::Var(x) => match &env[*x as usize] {
                    Some(cur) => cur == v,
                    None => {
                        env[*x as usize] = Some(v.clone());
                        self.trail.push(*x);
                        true
                    }
                },
                other => val(self.params, other, env) == Some(v),
            };
            if !ok {
                self.undo(mark, env);
                return false;
            }
        }
        true
    }

    fn undo(&mut self, mark: usize, env: &mut [Option<Val>]) {
        for x in self.trail.drain(mark..) {
            env[x as usize] = None;
        }
    }

    fn tick(&mut self) -> Result<(), Error> {
        self.stats.steps += 1;
        if self.stats.steps > self.limits.max_steps_k.saturating_mul(1000) {
            return Err(Error::Limit(format!(
                "more than {}k join steps",
                self.limits.max_steps_k
            )));
        }
        if self.stats.steps.is_multiple_of(4096) {
            if self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(Error::Limit("cancelled".into()));
            }
            if self.limits.deadline.is_some_and(|d| {
                self.clock
                    .is_some_and(|now| now().saturating_sub(self.started) > d)
            }) {
                return Err(Error::Limit(format!(
                    "over the deadline of {:?}",
                    self.limits.deadline.unwrap()
                )));
            }
        }
        Ok(())
    }

    /// Candidate tuples for an atom given the bound columns.
    fn candidates(
        &mut self,
        a: &Atom<R::Schema>,
        step: &Step,
        env: &[Option<Val>],
        rels: &Rels,
        delta_lit: bool,
    ) -> Result<Cand, R::Error> {
        let cols = &step.bound_cols;
        let params = self.params;
        match a.pred {
            Pred::Base(b) => {
                for &c in b.access_columns() {
                    if cols.contains(&c) {
                        let key = val(params, &a.args[c], env).unwrap();
                        return Ok(Cand::Owned(self.lookup(b, c, key)?));
                    }
                }
                if let (Some(s), true) = (&step.prefix, self.tuning.prefix_paths) {
                    return Ok(Cand::Owned(
                        self.with_prefix(b, val(params, s, env).unwrap())?,
                    ));
                }
                Ok(Cand::Owned(self.scan(b)?))
            }
            Pred::Local(p) => {
                let rel = if delta_lit {
                    &rels.delta[p as usize]
                } else {
                    &rels.full[p as usize]
                };
                if cols.is_empty() {
                    return Ok(Cand::All(rel.tuples.len()));
                }
                let ix = &rel.index[cols];
                let hit = if let [c] = cols[..] {
                    ix.get(std::slice::from_ref(val(params, &a.args[c], env).unwrap()))
                } else {
                    let key: Tuple = cols
                        .iter()
                        .map(|&c| val(params, &a.args[c], env).unwrap().clone())
                        .collect();
                    ix.get(&key)
                };
                Ok(Cand::Some(hit.cloned().unwrap_or_default()))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        body: &[Literal<R::Schema>],
        steps: &[Step],
        at: usize,
        delta: Option<usize>,
        env: &mut Vec<Option<Val>>,
        rels: &Rels,
        emit: &mut Emit<'_, R::Error>,
    ) -> Result<(), R::Error> {
        self.tick()?;
        let Some(step) = steps.get(at) else {
            return emit(env);
        };
        let lit = &body[step.lit];
        match lit {
            Literal::Pos(a) => {
                let is_delta = delta == Some(step.lit);
                let cands = self.candidates(a, step, env, rels, is_delta)?;
                let rel = match a.pred {
                    Pred::Local(p) => Some(if is_delta {
                        &rels.delta[p as usize]
                    } else {
                        &rels.full[p as usize]
                    }),
                    _ => None,
                };
                let n = cands.len();
                for k in 0..n {
                    let t: &[Val] = match &cands {
                        Cand::Owned(v) => &v[k],
                        Cand::All(_) => &rel.unwrap().tuples[k],
                        Cand::Some(ix) => &rel.unwrap().tuples[ix[k]],
                    };
                    let mark = self.trail.len();
                    if self.unify(&a.args, t, env) {
                        self.join(body, steps, at + 1, delta, env, rels, emit)?;
                        self.undo(mark, env);
                    }
                }
            }
            Literal::Neg(a) => {
                let anti = match a.pred {
                    Pred::Base(b) if step.anti => self.anti_set(b, &step.bound_cols)?,
                    _ => None,
                };
                let found = if let Some(set) = anti {
                    let params = self.params;
                    if let [c] = step.bound_cols[..] {
                        set.contains(std::slice::from_ref(val(params, &a.args[c], env).unwrap()))
                    } else {
                        let key: Tuple = step
                            .bound_cols
                            .iter()
                            .map(|&c| val(params, &a.args[c], env).unwrap().clone())
                            .collect();
                        set.contains(&key)
                    }
                } else {
                    let cands = self.candidates(a, step, env, rels, false)?;
                    let rel = match a.pred {
                        Pred::Local(p) => Some(&rels.full[p as usize]),
                        _ => None,
                    };
                    let mut found = false;
                    for k in 0..cands.len() {
                        let t: &[Val] = match &cands {
                            Cand::Owned(v) => &v[k],
                            Cand::All(_) => &rel.unwrap().tuples[k],
                            Cand::Some(ix) => &rel.unwrap().tuples[ix[k]],
                        };
                        let mark = self.trail.len();
                        if self.unify(&a.args, t, env) {
                            self.undo(mark, env);
                            found = true;
                            break;
                        }
                    }
                    found
                };
                if !found {
                    self.join(body, steps, at + 1, delta, env, rels, emit)?;
                }
            }
            Literal::Eq(x, y) => {
                let params = self.params;
                match (val(params, x, env), val(params, y, env)) {
                    (Some(a), Some(b)) => {
                        if a == b {
                            self.join(body, steps, at + 1, delta, env, rels, emit)?;
                        }
                    }
                    (Some(a), None) | (None, Some(a)) => {
                        let a = a.clone();
                        let Term::Var(v) = (if val(params, x, env).is_none() { x } else { y })
                        else {
                            unreachable!()
                        };
                        env[*v as usize] = Some(a);
                        self.join(body, steps, at + 1, delta, env, rels, emit)?;
                        env[*v as usize] = None;
                    }
                    _ => unreachable!("the planner orders an equation after one side is bound"),
                }
            }
            Literal::Ne(x, y) => {
                if val(self.params, x, env) != val(self.params, y, env) {
                    self.join(body, steps, at + 1, delta, env, rels, emit)?;
                }
            }
            Literal::StartsWith(x, y) => {
                let ok = matches!((val(self.params, x, env), val(self.params, y, env)), (Some(Val::Text(a)), Some(Val::Text(b))) if a.starts_with(b.as_str()));
                if ok {
                    self.join(body, steps, at + 1, delta, env, rels, emit)?;
                }
            }
        }
        Ok(())
    }
}

enum Cand {
    Owned(Rc<Vec<Tuple>>),
    All(usize),
    Some(Vec<usize>),
}

impl Cand {
    fn len(&self) -> usize {
        match self {
            Cand::Owned(v) => v.len(),
            Cand::All(n) => *n,
            Cand::Some(v) => v.len(),
        }
    }
}

struct Rels {
    full: Vec<Rel>,
    delta: Vec<Rel>,
}

/// A rule prepared for one semi-naive variant.
struct Variant {
    rule: usize,
    delta: Option<usize>,
    steps: Vec<Step>,
}

fn ground(t: &Term, env: &[Option<Val>], params: &[Val]) -> Val {
    match t {
        Term::Var(v) => env[*v as usize].clone().expect("safe rule"),
        Term::Param(p) => params[*p as usize].clone(),
        Term::Const(c) => c.clone(),
    }
}

/// The result of a run, before column names.
pub struct Evaluated {
    pub rows: Vec<Vec<Val>>,
    pub truncated: bool,
}

/// Evaluates a checked query. `strata` must be the strata of `q` (from
/// [`crate::check::stratify`]).
pub fn run<R: Relations>(
    exec: &mut Exec<R>,
    q: &Query<R::Schema>,
    strata: &[Vec<u32>],
) -> Result<Evaluated, R::Error> {
    if exec.params.len() != q.params.len() {
        return Err(Error::Check(format!(
            "the query takes {} parameters, {} given",
            q.params.len(),
            exec.params.len()
        ))
        .into());
    }
    for (i, (v, s)) in exec.params.iter().zip(&q.params).enumerate() {
        if v.sort() != *s {
            return Err(Error::Check(format!(
                "parameter {} must be {}, not {}",
                i + 1,
                s.as_str(),
                v.sort().as_str()
            ))
            .into());
        }
    }
    let n = q.preds.len();
    let mut rels = Rels {
        full: (0..n).map(|_| Rel::default()).collect(),
        delta: (0..n).map(|_| Rel::default()).collect(),
    };
    let params = exec.params;

    for stratum in strata {
        let in_s = |p: u32| stratum.contains(&p);
        let rules: Vec<usize> = (0..q.rules.len())
            .filter(|&i| in_s(q.rules[i].head))
            .collect();
        let recursive = |r: &Rule<R::Schema>| {
            r.body
                .iter()
                .enumerate()
                .filter_map(|(i, l)| match l {
                    Literal::Pos(Atom {
                        pred: Pred::Local(p),
                        ..
                    }) if in_s(*p) => Some(i),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // Variants: each rule once in the first round; each recursive
        // literal as the delta in later rounds.
        let plan = |r: &Rule<R::Schema>, first: Option<usize>| -> Vec<Step> {
            let mut bound = vec![false; r.vars as usize];
            let order = plan::order(&r.args, &r.body, &mut bound, first).expect("checked");
            steps(&r.body, &order, r.vars, &[])
        };
        let first_round: Vec<Variant> = rules
            .iter()
            .map(|&i| Variant {
                rule: i,
                delta: None,
                steps: plan(&q.rules[i], None),
            })
            .collect();
        let later: Vec<Variant> = rules
            .iter()
            .flat_map(|&i| recursive(&q.rules[i]).into_iter().map(move |d| (i, d)))
            .map(|(i, d)| Variant {
                rule: i,
                delta: Some(d),
                steps: plan(&q.rules[i], Some(d)),
            })
            .collect();

        let mut round = 0;
        loop {
            let variants = if round == 0 { &first_round } else { &later };
            if round > 0 && variants.is_empty() {
                break;
            }
            // Indexes the variants need.
            for v in variants {
                let r = &q.rules[v.rule];
                for s in &v.steps {
                    if let Literal::Pos(Atom {
                        pred: Pred::Local(p),
                        ..
                    })
                    | Literal::Neg(Atom {
                        pred: Pred::Local(p),
                        ..
                    }) = &r.body[s.lit]
                    {
                        let b = rels.full[*p as usize].ensure_index(&s.bound_cols);
                        exec.charge(b)?;
                        if v.delta == Some(s.lit) {
                            let b = rels.delta[*p as usize].ensure_index(&s.bound_cols);
                            exec.charge(b)?;
                        }
                    }
                }
            }
            // New tuples of this round, deduplicated as they are produced
            // against everything known, so duplicates never accumulate.
            let mut fresh: Vec<Rel> = (0..n).map(|_| Rel::default()).collect();
            let max_derived = exec.limits.max_derived;
            let max_bytes = exec.limits.max_bytes;
            let mut derived = exec.stats.derived;
            let held = exec.held.clone();
            for v in variants {
                let r = &q.rules[v.rule];
                let mut env = vec![None; r.vars as usize];
                let full = &rels.full[r.head as usize];
                let fresh_p = &mut fresh[r.head as usize];
                let mut emit = |env: &[Option<Val>]| -> Result<(), R::Error> {
                    let t: Tuple = r.args.iter().map(|t| ground(t, env, params)).collect();
                    let b = tuple_bytes(&t);
                    if !full.set.contains(&t) && fresh_p.insert(t) {
                        derived += 1;
                        // The fresh list and set now, the full list and set
                        // after the round: four copies.
                        if derived > max_derived {
                            return Err(Error::Limit(format!(
                                "more than {max_derived} derived tuples"
                            ))
                            .into());
                        }
                        charge(&held, 4 * b, max_bytes)?;
                    }
                    Ok(())
                };
                exec.join(&r.body, &v.steps, 0, v.delta, &mut env, &rels, &mut emit)?;
            }
            exec.stats.derived = derived;
            exec.stats.bytes = exec.held.get();
            exec.stats.iterations += 1;
            let mut any = false;
            for &p in stratum {
                let new = std::mem::take(&mut fresh[p as usize]);
                for t in &new.tuples {
                    rels.full[p as usize].insert(t.clone());
                }
                any |= !new.tuples.is_empty();
                rels.delta[p as usize] = Rel {
                    tuples: new.tuples,
                    set: new.set,
                    index: HashMap::new(),
                };
            }
            round += 1;
            if !any || later.is_empty() {
                break;
            }
        }
    }

    // The select.
    let s = &q.select;
    let out_terms: Vec<Term> = s
        .outputs
        .iter()
        .map(|o| match o {
            Output::Var(v) | Output::Count(v) => Term::Var(*v),
        })
        .collect();
    let mut bound = vec![false; s.vars as usize];
    let order = plan::order(&out_terms, &s.body, &mut bound, None).expect("checked");
    let st = steps(&s.body, &order, s.vars, &[]);
    for step in &st {
        if let Literal::Pos(Atom {
            pred: Pred::Local(p),
            ..
        })
        | Literal::Neg(Atom {
            pred: Pred::Local(p),
            ..
        }) = &s.body[step.lit]
        {
            let b = rels.full[*p as usize].ensure_index(&step.bound_cols);
            exec.charge(b)?;
        }
    }
    let has_count = s.outputs.iter().any(|o| matches!(o, Output::Count(_)));
    let mut env = vec![None; s.vars as usize];
    let max_bytes = exec.limits.max_bytes;
    let held = exec.held.clone();
    let mut rows: Vec<Tuple> = Vec::new();
    if has_count {
        // Grouped as solutions arrive: the plain outputs are the group key,
        // and each counted output keeps the set of its distinct values in
        // the group. Counting distinct values per group does not need the
        // distinct rows first. Groups plus distinct counted values are
        // bounded like derived tuples.
        let group_cols: Vec<usize> = (0..s.outputs.len())
            .filter(|&i| matches!(s.outputs[i], Output::Var(_)))
            .collect();
        let count_cols: Vec<usize> = (0..s.outputs.len())
            .filter(|&i| matches!(s.outputs[i], Output::Count(_)))
            .collect();
        let cap = exec.limits.max_derived;
        let mut entries: u64 = 0;
        let mut groups: Vec<(Tuple, Vec<HashSet<Val>>)> = Vec::new();
        let mut gi: HashMap<Tuple, usize> = HashMap::new();
        {
            let mut emit = |env: &[Option<Val>]| -> Result<(), R::Error> {
                let get = |c: usize| val(params, &out_terms[c], env).expect("safe select");
                let hit = if let [c] = group_cols[..] {
                    gi.get(std::slice::from_ref(get(c))).copied()
                } else {
                    gi.get(
                        &group_cols
                            .iter()
                            .map(|&c| get(c).clone())
                            .collect::<Tuple>(),
                    )
                    .copied()
                };
                let g = match hit {
                    Some(g) => g,
                    None => {
                        let key: Tuple = group_cols.iter().map(|&c| get(c).clone()).collect();
                        charge(&held, 2 * tuple_bytes(&key), max_bytes)?;
                        entries += 1;
                        gi.insert(key.clone(), groups.len());
                        groups.push((key, vec![HashSet::new(); count_cols.len()]));
                        groups.len() - 1
                    }
                };
                for (j, &c) in count_cols.iter().enumerate() {
                    let v = get(c);
                    if !groups[g].1[j].contains(v) {
                        charge(&held, tuple_bytes(std::slice::from_ref(v)), max_bytes)?;
                        entries += 1;
                        groups[g].1[j].insert(v.clone());
                    }
                }
                if entries > cap {
                    return Err(Error::Limit(format!(
                        "more than {cap} groups and distinct values while counting"
                    ))
                    .into());
                }
                Ok(())
            };
            exec.join(&s.body, &st, 0, None, &mut env, &rels, &mut emit)?;
        }
        rows = groups
            .into_iter()
            .map(|(key, counts)| {
                let mut k = key.into_iter();
                let mut n = counts.into_iter();
                s.outputs
                    .iter()
                    .map(|o| match o {
                        Output::Var(_) => k.next().unwrap(),
                        Output::Count(_) => Val::Int(n.next().unwrap().len() as i64),
                    })
                    .collect()
            })
            .collect();
        if rows.is_empty() && group_cols.is_empty() {
            // Counting over no solutions gives one row of zeros, as in SQL.
            rows.push(vec![Val::Int(0); s.outputs.len()]);
        }
    } else {
        // The select stops once it has one row more than the cap, to know
        // it truncated.
        let cap = exec.limits.max_rows.saturating_add(1);
        let mut seen: HashSet<Tuple> = HashSet::new();
        let mut full_stop = false;
        {
            let mut emit = |env: &[Option<Val>]| -> Result<(), R::Error> {
                let t: Tuple = out_terms.iter().map(|t| ground(t, env, params)).collect();
                if !seen.contains(&t) {
                    charge(&held, 2 * tuple_bytes(&t), max_bytes)?;
                    seen.insert(t.clone());
                    rows.push(t);
                    if rows.len() >= cap {
                        full_stop = true;
                        return Err(Error::Limit("rows".into()).into());
                    }
                }
                Ok(())
            };
            match exec.join(&s.body, &st, 0, None, &mut env, &rels, &mut emit) {
                // The sentinel above: nothing runs after `emit` fails.
                Err(_) if full_stop => {}
                other => other?,
            }
        }
    }
    exec.stats.bytes = exec.held.get();
    let truncated = rows.len() > exec.limits.max_rows;
    rows.truncate(exec.limits.max_rows);
    Ok(Evaluated { rows, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_schema::Base;
    use sophia_hash::Digest;

    fn neg(args: Vec<Term>) -> Literal<Base> {
        Literal::Neg(Atom {
            pred: Pred::Base(Base::Refs),
            args,
        })
    }

    /// The deadline is read from the clock the caller gives.
    #[test]
    fn a_caller_s_clock_bounds_a_run() {
        use std::sync::atomic::{AtomicU64, Ordering};
        /// Each reading is a second after the last.
        fn ticking() -> Duration {
            static SECONDS: AtomicU64 = AtomicU64::new(0);
            Duration::from_secs(SECONDS.fetch_add(1, Ordering::Relaxed))
        }
        struct Many;
        impl Relations for Many {
            type Schema = Base;
            type Error = Error;
            fn probe(&self, _: Base, _: usize, _: &Val) -> Result<Vec<Tuple>, Error> {
                Ok(Vec::new())
            }
            fn scan(&self, _: Base) -> Result<Vec<Tuple>, Error> {
                Ok((0..100)
                    .map(|i| vec![Val::Id(Digest::of(&[i])), Val::Text("k".to_string())])
                    .collect())
            }
            fn prefix(&self, _: Base, _: &str) -> Result<Vec<Tuple>, Error> {
                Ok(Vec::new())
            }
        }
        let text = "select a, b where def(a, _) && def(b, _)";
        let (query, names) = crate::syntax::parse::<Base>(text).unwrap();
        let strata = crate::check::check(&query, &names).unwrap().strata;
        let limits = Limits {
            deadline: Some(Duration::from_millis(1)),
            ..Limits::default()
        };
        let mut exec = Exec::new(&Many, &[], limits).with_clock(ticking);
        let Err(e) = run(&mut exec, &query, &strata) else {
            panic!("the deadline is past")
        };
        assert!(e.to_string().contains("deadline"), "{e}");
    }

    /// An anti-join answers a negation only when its unbound arguments are
    /// distinct variables: `!refs(x, x)` with `x` unbound asks for a
    /// self-reference, which the projection on no columns cannot see.
    #[test]
    fn anti_join_needs_distinct_free_variables() {
        let def = Literal::Pos(Atom {
            pred: Pred::Base(Base::Def),
            args: vec![Term::Var(0), Term::Var(1)],
        });
        for (lit, anti) in [
            (neg(vec![Term::Var(2), Term::Var(2)]), false),
            (neg(vec![Term::Var(2), Term::Var(3)]), true),
            (neg(vec![Term::Var(0), Term::Var(0)]), true),
            (neg(vec![Term::Var(2), Term::Var(0)]), true),
            (
                neg(vec![Term::Const(Val::Id(Digest::of(b"x"))), Term::Var(2)]),
                true,
            ),
        ] {
            let body = vec![def.clone(), lit];
            let st = steps(&body, &[0, 1], 4, &[]);
            assert_eq!(st[1].anti, anti, "{:?}", body[1]);
        }
    }
}
