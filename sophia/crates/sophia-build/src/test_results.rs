//! `test` definitions: running them, and keeping their results as facts
//! (B-128, SR-54). See `test_results.md`.

use std::collections::{BTreeMap, HashMap};

use sophia_hash::Digest;
use sophia_store::{Backend, Fact, Input, Store, StoreError};
use sophialang_core::{Definitions, Kind, LANG};
use sophialang_eval::{Limits, NoMethods, Outcome, VERSION, test_in};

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

impl Verdict {
    /// Runs a test. Also says whether its id settles the verdict: not when
    /// it used a struct, whose layout may change under the same id.
    pub(crate) fn of(defs: &dyn Definitions, id: &Digest, limits: Limits) -> (Verdict, bool) {
        let (outcome, trace) = test_in(defs, &NoMethods, id, limits);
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
        (verdict, settled && trace.structs.is_empty())
    }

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

/// The interpreter and its limits: a result holds for these.
fn version(l: Limits) -> String {
    format!(
        "{VERSION} steps={} depth={} values={}",
        l.steps, l.depth, l.values
    )
}

/// Runs every named `test` of a store that has no result yet for this
/// interpreter and these limits, and keeps the new results as facts. All
/// results, in the order of their names.
///
/// A test's id covers everything it can read, so an unchanged id has an
/// unchanged result, unless it uses a struct: such a test runs every time.
/// Generic functions are not run here yet (B-131, slice b).
pub fn test_store<B: Backend>(
    store: &Store<B>,
    limits: Limits,
) -> Result<Vec<TestResult>, StoreError> {
    let version = version(limits);
    let (results, new) = store.read(|tx| {
        let mut verdicts: HashMap<Digest, Option<(Verdict, bool)>> = tx
            .records_of_kind(Some(Kind::Test.as_str()), usize::MAX)?
            .into_iter()
            .map(|id| (id, None))
            .collect();
        let mut tests: BTreeMap<String, Digest> = BTreeMap::new();
        let mut names: HashMap<Digest, String> = HashMap::new();
        for n in tx.names_under("", usize::MAX)? {
            let id = n.target.digest();
            if verdicts.contains_key(&id) {
                tests.insert(n.path.clone(), id);
            }
            names.entry(id).or_insert(n.path);
        }
        let defs = Stored::new(tx);
        let mut new = Vec::new();
        let mut results = Vec::new();
        for (name, id) in tests {
            if let Some(None) = verdicts.get(&id) {
                if tx.record(&id)?.is_none_or(|r| r.lang != LANG) {
                    continue;
                }
                let facts = tx.facts_of(&id)?;
                let ours =
                    |f: &&Fact| f.kind == TEST_RESULT && f.by == TOOL && f.by_version == version;
                let found = facts.iter().filter(ours);
                let kept = found.filter_map(|f| Verdict::decode(&f.value)).next();
                let verdict = match kept {
                    Some(v) => (v, true),
                    None => {
                        let (v, settled) = Verdict::of(&defs, &id, limits);
                        defs.result()?;
                        if settled {
                            new.push(Fact::new(
                                TEST_RESULT,
                                id,
                                v.encode(),
                                (TOOL, &version),
                                vec![Input::Content(id)],
                                sophia_store::logic::now(),
                            ));
                        }
                        (v, false)
                    }
                };
                verdicts.insert(id, Some(verdict));
            }
            let Some(Some((verdict, kept))) = verdicts.get(&id) else {
                continue;
            };
            let name_of = |d: &Digest| names.get(d).cloned().unwrap_or_else(|| d.short(12));
            results.push(TestResult {
                name,
                problem: verdict.problem(&name_of),
                kept: *kept,
            });
        }
        Ok((results, new))
    })?;
    if !new.is_empty() {
        store.record_facts(&new)?;
    }
    Ok(results)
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
            assert_eq!(Verdict::decode(&v.encode()), Some(v));
        }
        for bad in [&b""[..], b"passed\0", b"broken", b"broken\0xy\0e", b"\xff"] {
            assert_eq!(Verdict::decode(bad), None);
        }
    }
}
