//! `test` definitions: running them in a world, and keeping their results as
//! facts (B-128, B-131, SR-54, SR-76). See `test_results.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sophia_hash::{Digest, NominalId};
use sophia_store::{Backend, Call, Fact, Input, ReadTx, Signature, Store, StoreError};
use sophialang_core::methods::{Lattice, method_type};
use sophialang_core::{Definitions, Kind, LANG};
use sophialang_eval::{Limits, Outcome, Trace, VERSION, World, test_in};

use crate::check::Stored;

/// The kind of a fact that holds a test's result (SPEC-001 §8).
pub const TEST_RESULT: &str = "test-result";
const TOOL: &str = "sophialang-eval";

/// What a `test` definition gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestResult {
    /// The test's full name.
    pub name: String,
    /// `None` when it passed, else why it did not.
    pub problem: Option<String>,
    /// Whether it comes from an earlier run.
    pub kept: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    Passed,
    /// With the two sides, when the test is a comparison.
    False(Option<(String, String)>),
    /// It has no result. `at` is the definition that was running.
    Broken {
        at: Option<Digest>,
        error: String,
    },
}

/// The methods a store has in one world.
pub(crate) struct Methods<'a>(pub &'a BTreeMap<NominalId, Vec<Digest>>);

impl World for Methods<'_> {
    fn methods(&self, generic: &NominalId) -> Option<Vec<Digest>> {
        self.0.get(generic).cloned()
    }
}

/// A test that ran.
pub(crate) struct Ran {
    pub verdict: Verdict,
    /// Whether its id, and what the trace says it read, settle the verdict.
    settled: bool,
    trace: Trace,
}

impl Ran {
    pub(crate) fn of(
        defs: &dyn Definitions,
        world: &dyn World,
        id: &Digest,
        limits: Limits,
    ) -> Ran {
        let (outcome, trace) = test_in(defs, world, id, limits);
        let (verdict, settled) = match outcome {
            Ok(Outcome::Passed { .. }) => (Verdict::Passed, true),
            Ok(Outcome::Failed { sides }) => (Verdict::False(sides), true),
            Err(f) => {
                let broken = Verdict::Broken {
                    at: f.at.filter(|at| at != id),
                    error: f.error.to_string(),
                };
                (broken, f.error.is_settled())
            }
        };
        Ran {
            verdict,
            settled,
            trace,
        }
    }
}

impl Verdict {
    /// Why the test did not pass.
    pub(crate) fn problem(&self, name_of: &dyn Fn(&Digest) -> String) -> Option<String> {
        Some(match self {
            Verdict::Passed => return None,
            Verdict::False(Some((l, r))) => format!("it is false, for {l} and {r}"),
            Verdict::False(None) => "it is false".into(),
            Verdict::Broken { at: None, error } => error.clone(),
            Verdict::Broken {
                at: Some(at),
                error,
            } => format!("{error} (in {})", name_of(at)),
        })
    }

    /// As a fact's value: fields with a zero byte between them. A shown value
    /// has no zero byte: text in it is escaped.
    fn encode(&self) -> Vec<u8> {
        let text = match self {
            Verdict::Passed => "passed".into(),
            Verdict::False(None) => "false".into(),
            Verdict::False(Some((l, r))) => format!("false\0{l}\0{r}"),
            Verdict::Broken { at, error } => {
                let at = at.map(|d| d.to_hex()).unwrap_or_default();
                format!("broken\0{at}\0{error}")
            }
        };
        text.into_bytes()
    }

    fn decode(value: &[u8]) -> Option<Verdict> {
        let text = std::str::from_utf8(value).ok()?;
        let fields: Vec<&str> = text.splitn(3, '\0').collect();
        Some(match fields[..] {
            ["passed"] => Verdict::Passed,
            ["false"] => Verdict::False(None),
            ["false", l, r] => Verdict::False(Some((l.into(), r.into()))),
            ["broken", at, error] => Verdict::Broken {
                at: match at {
                    "" => None,
                    hex => Some(hex.parse().ok()?),
                },
                error: error.into(),
            },
            _ => return None,
        })
    }
}

/// What a kept result says: the verdict, and the `dispatch` facts it rests
/// on, each with its caller.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    verdict: Verdict,
    calls: Vec<(Digest, Digest)>,
}

impl Kept {
    /// The calls follow a byte 1, which no verdict holds, as `caller:fact`.
    fn encode(&self) -> Vec<u8> {
        let mut out = self.verdict.encode();
        for (i, (caller, fact)) in self.calls.iter().enumerate() {
            out.push(if i == 0 { 1 } else { b' ' });
            out.extend(format!("{}:{}", caller.to_hex(), fact.to_hex()).bytes());
        }
        out
    }

    fn decode(value: &[u8]) -> Option<Kept> {
        let (verdict, calls) = match value.iter().rposition(|b| *b == 1) {
            Some(i) => (&value[..i], std::str::from_utf8(&value[i + 1..]).ok()?),
            None => (value, ""),
        };
        let call = |c: &str| {
            let (caller, fact) = c.split_once(':')?;
            Some((caller.parse().ok()?, fact.parse().ok()?))
        };
        Some(Kept {
            verdict: Verdict::decode(verdict)?,
            calls: calls
                .split(' ')
                .filter(|c| !c.is_empty())
                .map(call)
                .collect::<Option<_>>()?,
        })
    }
}

/// The interpreter, what a result records, and the limits: a result holds
/// for these. `reads=1`: with the relations and calls it rests on.
fn version(l: Limits) -> String {
    format!(
        "{VERSION} reads=1 steps={} depth={} values={}",
        l.steps, l.depth, l.values
    )
}

/// What the tests of a store gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRun {
    /// The world they ran in (SPEC-006 §2).
    pub world: Digest,
    /// In the order of the tests' names.
    pub results: Vec<TestResult>,
}

/// Runs the named `test`s of a store.
///
/// Without `world`, in the current one: a test whose kept result still holds
/// does not run, and new results are kept as facts, with the `dispatch` facts
/// they rest on. With `world`, every test runs with the methods and structs
/// of that world, and nothing is written.
pub fn test_store<B: Backend>(
    store: &Store<B>,
    limits: Limits,
    world: Option<Digest>,
) -> Result<TestRun, StoreError> {
    let id = match world {
        Some(w) => w,
        None => store.snapshot_world()?,
    };
    let members = store.world(&id)?;
    let (tests, names) = store.read(named_tests)?;
    let mut found: BTreeMap<Digest, (Verdict, bool)> = BTreeMap::new();
    if world.is_none() {
        let version = version(limits);
        for test in tests.values() {
            if let Some(v) = kept(store, test, &version)? {
                found.insert(*test, (v, true));
            }
        }
    }
    let to_run: BTreeSet<Digest> = tests.values().copied().collect();
    let to_run: Vec<Digest> = to_run
        .into_iter()
        .filter(|t| !found.contains_key(t))
        .collect();
    let ran = store.read(|tx| {
        let defs = Stored::in_world(tx, &members);
        let mut out = Vec::new();
        for test in &to_run {
            let ran = Ran::of(&defs, &Methods(&members), test, limits);
            defs.result()?;
            let read = relations_read(tx, &ran.trace, &members)?;
            out.push((*test, ran, read));
        }
        Ok(out)
    })?;
    if world.is_none() {
        keep(store, &id, &version(limits), &ran)?;
    }
    for (test, ran, _) in ran {
        found.insert(test, (ran.verdict, false));
    }
    let name_of = |d: &Digest| names.get(d).cloned().unwrap_or_else(|| d.short(12));
    let results = tests
        .into_iter()
        .map(|(name, test)| {
            let (verdict, kept) = &found[&test];
            TestResult {
                name,
                problem: verdict.problem(&name_of),
                kept: *kept,
            }
        })
        .collect();
    Ok(TestRun { world: id, results })
}

type NamedTests = (BTreeMap<String, Digest>, HashMap<Digest, String>);

/// The tests by name, and a name of every definition.
fn named_tests(tx: &dyn ReadTx) -> Result<NamedTests, StoreError> {
    let mut ours = BTreeSet::new();
    for id in tx.records_of_kind(Some(Kind::Test.as_str()), usize::MAX)? {
        if tx.record(&id)?.is_some_and(|r| r.lang == LANG) {
            ours.insert(id);
        }
    }
    let mut tests = BTreeMap::new();
    let mut names = HashMap::new();
    for n in tx.names_under("", usize::MAX)? {
        let id = n.target.digest();
        if ours.contains(&id) {
            tests.insert(n.path.clone(), id);
        }
        names.entry(id).or_insert(n.path);
    }
    Ok((tests, names))
}

/// The relations a run read, at their versions. `None` when one is not what
/// it was in the run's world: another writer came in between.
fn relations_read(
    tx: &dyn ReadTx,
    trace: &Trace,
    world: &BTreeMap<NominalId, Vec<Digest>>,
) -> Result<Option<Vec<Input>>, StoreError> {
    let generics = trace.calls.iter().map(|c| c.generic);
    let read: BTreeSet<NominalId> = generics
        .chain(trace.absent.iter().copied())
        .chain(trace.structs.iter().copied())
        .collect();
    let mut out = Vec::new();
    for nominal in read {
        let version = tx.nominal(&nominal)?.map(|n| n.version);
        let mut now: Vec<Digest> = tx
            .relation(&nominal)?
            .into_iter()
            .map(|e| e.member)
            .collect();
        now.sort();
        if world.get(&nominal).map_or(&[][..], Vec::as_slice) != now {
            return Ok(None);
        }
        out.push(Input::Relation {
            nominal,
            version: version.unwrap_or(0),
        });
    }
    Ok(Some(out))
}

/// The result kept for a test, if one holds in the current world.
fn kept<B: Backend>(
    store: &Store<B>,
    test: &Digest,
    version: &str,
) -> Result<Option<Verdict>, StoreError> {
    let mut facts = store.read(|tx| tx.facts_of(test))?;
    facts.retain(|f| f.kind == TEST_RESULT && f.by == TOOL && f.by_version == version);
    facts.sort_by_key(|f| std::cmp::Reverse((f.derived_at, f.id)));
    for f in &facts {
        if let Some(k) = Kept::decode(&f.value)
            && holds(store, f, &k)?
        {
            return Ok(Some(k.verdict));
        }
    }
    Ok(None)
}

/// Whether a result still holds. One whose relations have not moved does. A
/// generic function that has moved is looked at more closely: each call of it
/// must reach what it reached.
fn holds<B: Backend>(store: &Store<B>, f: &Fact, k: &Kept) -> Result<bool, StoreError> {
    if !store.is_stale(f)? {
        return Ok(true);
    }
    let mut calls: HashMap<NominalId, Vec<Fact>> = HashMap::new();
    for (caller, id) in &k.calls {
        let facts = store.read(|tx| tx.facts_of(caller))?;
        let fact = facts.into_iter().find(|f| f.id == *id);
        let Some((fact, d)) = fact.and_then(|f| {
            let d = sophia_store::dispatch::decode_dispatch(&f)?;
            Some((f, d))
        }) else {
            return Ok(false);
        };
        calls.entry(d.call.generic).or_default().push(fact);
    }
    for i in &f.inputs {
        let Input::Relation { nominal, version } = i else {
            continue;
        };
        let now = store.read(|tx| tx.nominal(nominal))?;
        if now.map_or(0, |n| n.version) == *version {
            continue;
        }
        let Some(calls) = calls.get(nominal) else {
            return Ok(false);
        };
        record_signatures(store, [*nominal])?;
        for c in calls {
            if store.is_stale(c)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Records the signatures of these generic functions' methods that have none:
/// a call's staleness is judged by them.
fn record_signatures<B: Backend>(
    store: &Store<B>,
    generics: impl IntoIterator<Item = NominalId>,
) -> Result<(), StoreError> {
    let mut methods = Vec::new();
    for g in generics {
        let members = store.read(|tx| tx.relation(&g))?;
        methods.extend(members.into_iter().map(|e| e.member));
    }
    // One whose types have changed since counts as none.
    let mut new = Vec::new();
    for m in methods {
        if store.signature(&m)?.is_none() {
            new.push(m);
        }
    }
    let signatures = store.read(|tx| {
        let defs = Stored::new(tx);
        let mut out = Vec::new();
        for m in new {
            // A method of another language has its signature from that.
            if let Some((def, group)) = defs.load(&m) {
                let ty = method_type(&defs, &def, &group).ty;
                let mut lattice = Lattice::default();
                lattice.declare_from(&defs, &ty);
                out.push((m, Signature::declared(ty, lattice.declarations())));
            }
            defs.result()?;
        }
        Ok(out)
    })?;
    if !signatures.is_empty() {
        store.record_signatures(&signatures)?;
    }
    Ok(())
}

/// Keeps what tests gave in the world `world`, and the calls they made.
fn keep<B: Backend>(
    store: &Store<B>,
    world: &Digest,
    version: &str,
    ran: &[(Digest, Ran, Option<Vec<Input>>)],
) -> Result<(), StoreError> {
    let mut calls = Vec::new();
    // For each test, which of `calls` are its own.
    let mut own = Vec::new();
    for (_, r, read) in ran {
        let first = calls.len();
        if read.is_some() {
            calls.extend(r.trace.calls.iter().filter_map(|c| {
                Some(Call {
                    caller: c.caller?,
                    generic: c.generic,
                    sig: Signature::declared(
                        c.args.clone(),
                        c.types.iter().map(|(n, d)| (n.as_str(), d)),
                    ),
                    invoke: false,
                })
            }));
        }
        own.push(first..calls.len());
    }
    let generics: BTreeSet<NominalId> = calls.iter().map(|c| c.generic).collect();
    record_signatures(store, generics)?;
    let facts = match calls[..] {
        [] => Vec::new(),
        _ => store.record_dispatch_in(world, &calls)?,
    };
    let mut results = Vec::new();
    for ((test, r, read), own) in ran.iter().zip(own) {
        let Some(read) = read.as_ref().filter(|_| r.settled) else {
            continue;
        };
        let kept = Kept {
            verdict: r.verdict.clone(),
            calls: facts[own].iter().map(|f| (f.subject, f.id)).collect(),
        };
        let mut inputs = vec![Input::Content(*test)];
        inputs.extend(read);
        results.push(Fact::new(
            TEST_RESULT,
            *test,
            kept.encode(),
            (TOOL, version),
            inputs,
            sophia_store::logic::now(),
        ));
    }
    if !results.is_empty() {
        store.record_facts(&results)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_read_back() {
        let sides = |l: &str, r: &str| Verdict::False(Some((l.into(), r.into())));
        for v in [
            Verdict::Passed,
            Verdict::False(None),
            sides("succ(zero)", "zero"),
            sides("", ""),
            Verdict::Broken {
                at: None,
                error: "it reached a hole".into(),
            },
            Verdict::Broken {
                at: Some(Digest::of(b"a")),
                error: "a\0b".into(),
            },
        ] {
            assert_eq!(Verdict::decode(&v.encode()), Some(v.clone()));
            let id = |t: &str| Digest::of(t.as_bytes());
            for calls in [vec![], vec![(id("f"), id("1")), (id("g"), id("2"))]] {
                let verdict = v.clone();
                let k = Kept { verdict, calls };
                assert_eq!(Kept::decode(&k.encode()), Some(k));
            }
        }
        assert_eq!(Kept::decode(b"passed\x01ab:cd"), None);
        for bad in [&b""[..], b"passed\0", b"broken", b"broken\0xy\0e", b"\xff"] {
            assert_eq!(Verdict::decode(bad), None);
        }
    }
}
