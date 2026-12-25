//! Records of runs (WP-38, LT-13, WF-02): what was run, with what, and what
//! came out, so that two runs can be compared and one can be repeated. One
//! mechanism for a model's inference or training, a workflow and a task.
//! Design: vault `decisions/ADR-0034 Run records.md`.
//!
//! A run has a head ([`Run`]), its steps ([`Step`], a workflow's) and its
//! measured series ([`Series`]: losses, energies, a belief's mean), each its
//! own record: a list of runs reads heads only, and a value that arrives
//! rewrites one series. The full trace is a file beside the run
//! ([`Run::trace`]), never here (ADR-0026).
//!
//! Nothing here keeps time or makes random numbers: the caller gives both.

use crate::{put_in, tables, Batch, Entries, Key, Record, StateError, StateStore, Typed};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A run: its start in milliseconds in the high half, so ids sort by time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RunId(pub u128);

impl RunId {
    pub fn new(now_ms: u64, random: u64) -> Self {
        Self((now_ms as u128) << 64 | random as u128)
    }

    pub fn started_ms(self) -> u64 {
        (self.0 >> 64) as u64
    }
}

/// Where a run or a step stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Done,
    Failed {
        message: String,
    },
    Cancelled,
    /// It was running when its process ended: nobody knows how it went on.
    Lost,
}

/// Data a run read: LT-09's binding, part of the run and not of the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// The model's variable or the step's input.
    pub name: String,
    /// The source's id.
    pub source: String,
    /// A query, or a path in the source.
    pub query: String,
    /// The content hash of what was read, when it was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// Something a run left behind: a checkpoint (LT-15), a table, a figure.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    pub name: String,
    /// Free text for people and views: `checkpoint`, `table`, `figure`.
    pub kind: String,
    /// Where it is: a path in the run's source.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// The head of a run. Every field that says *with what* is set when it
/// starts and not changed afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: RunId,
    /// What ran it: `rxinfer`, `lux`, `workflow`, `task`.
    pub kind: String,
    pub title: String,
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    /// The window or process that writes the record.
    pub process: String,
    /// When it last wrote. A run that is open and silent for [`SILENT_MS`] is
    /// lost ([`Run::is_silent`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_ms: Option<u64>,
    /// The source and the document it was started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<(String, String)>,
    /// The content hash of the model, flow or script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Parameters as they were given. Never a secret: name it in `secrets`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<Binding>,
    /// What it ran in, by name: `julia`, `Manifest.toml` (its hash), `moonkale`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub environment: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// The names of the secrets it used, never their values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
    /// The run this one repeats or varies (LT-14).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<RunId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<Output>,
    /// The file with everything that was sent, in the run's source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<String>,
    /// Kept by [`Runs::prune`].
    #[serde(default)]
    pub pinned: bool,
}

impl Run {
    pub fn new(id: RunId, kind: &str, title: &str, process: &str) -> Self {
        Self {
            id,
            kind: kind.into(),
            title: title.into(),
            status: RunStatus::Running,
            ended_ms: None,
            process: process.into(),
            seen_ms: None,
            from: None,
            model: None,
            params: BTreeMap::new(),
            data: Vec::new(),
            environment: BTreeMap::new(),
            seed: None,
            secrets: Vec::new(),
            derived_from: None,
            outputs: Vec::new(),
            trace: None,
            pinned: false,
        }
    }

    /// It is open, and whoever wrote it has been silent too long. A writer
    /// that comes back (a laptop that slept) opens it again by writing.
    pub fn is_silent(&self, now_ms: u64) -> bool {
        let seen = self.seen_ms.unwrap_or(self.id.started_ms());
        self.status == RunStatus::Running && now_ms.saturating_sub(seen) > SILENT_MS
    }
}

/// How often the writer of an open run says that it is there, even without
/// anything new.
pub const SEEN_EVERY_MS: u64 = 30_000;
/// After this long without a word an open run is lost. A browser lets a page
/// in the background work about once a minute.
pub const SILENT_MS: u64 = 5 * 60_000;

impl Record for Run {
    const TABLE: &'static str = tables::RUNS;
    const VERSION: u32 = 1;
}

/// The most of a step's log that is kept, its end.
pub const LOG_BYTES: usize = 64 * 1024;

/// One step of a workflow: what went in, what came out, what it said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The block of the flow.
    pub block: String,
    pub status: RunStatus,
    pub started_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<u64>,
    /// The content hashes of its inputs, by port: the same ones need no new run (WF-03).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<Output>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub log: String,
    /// Bytes of the log dropped from its start.
    #[serde(default)]
    pub log_dropped: u64,
}

impl Step {
    pub fn new(block: &str, started_ms: u64) -> Self {
        Self {
            block: block.into(),
            status: RunStatus::Running,
            started_ms,
            ended_ms: None,
            inputs: BTreeMap::new(),
            outputs: Vec::new(),
            log: String::new(),
            log_dropped: 0,
        }
    }

    /// Adds to the log, which keeps its last [`LOG_BYTES`].
    pub fn say(&mut self, text: &str) {
        self.log.push_str(text);
        if self.log.len() > LOG_BYTES {
            let mut cut = self.log.len() - LOG_BYTES;
            while !self.log.is_char_boundary(cut) {
                cut += 1;
            }
            self.log.drain(..cut);
            self.log_dropped += cut as u64;
        }
    }
}

impl Record for Step {
    const TABLE: &'static str = tables::RUN_STEPS;
    const VERSION: u32 = 1;
}

/// The most buckets a series keeps.
pub const SERIES_BUCKETS: usize = 1024;

/// What a stretch of a series was like. A plot draws `min` to `max`, so a
/// spike stays visible however long the run is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    /// The steps of its first and last value.
    pub first: u64,
    pub last: u64,
    pub min: f64,
    pub max: f64,
    /// Its last value.
    pub value: f64,
    pub count: u64,
}

/// One number over a run's steps, in at most [`SERIES_BUCKETS`] buckets of
/// equally many values: when they are used up, neighbours are joined.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Series {
    /// How many values a full bucket holds.
    pub width: u64,
    pub buckets: Vec<Bucket>,
    /// The step of the first value that was no number (NaN or infinite), and
    /// how many there were: where a divergence began (LT-19).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_bad: Option<u64>,
    #[serde(default)]
    pub bad: u64,
}

impl Default for Series {
    fn default() -> Self {
        Self {
            width: 1,
            buckets: Vec::new(),
            first_bad: None,
            bad: 0,
        }
    }
}

impl Record for Series {
    const TABLE: &'static str = tables::RUN_SERIES;
    const VERSION: u32 = 1;
}

impl Series {
    pub fn push(&mut self, step: u64, value: f64) {
        if !value.is_finite() {
            self.first_bad.get_or_insert(step);
            self.bad += 1;
            return;
        }
        if let Some(open) = self.buckets.last_mut().filter(|b| b.count < self.width) {
            open.last = step;
            open.min = open.min.min(value);
            open.max = open.max.max(value);
            open.value = value;
            open.count += 1;
            return;
        }
        if self.buckets.len() >= SERIES_BUCKETS {
            self.halve();
        }
        self.buckets.push(Bucket {
            first: step,
            last: step,
            min: value,
            max: value,
            value,
            count: 1,
        });
    }

    fn halve(&mut self) {
        self.width *= 2;
        self.buckets = self
            .buckets
            .chunks(2)
            .map(|pair| {
                let (a, b) = (&pair[0], pair.last().unwrap());
                Bucket {
                    first: a.first,
                    last: b.last,
                    min: a.min.min(b.min),
                    max: a.max.max(b.max),
                    value: b.value,
                    count: pair.iter().map(|bucket| bucket.count).sum(),
                }
            })
            .collect();
    }

    /// The last value that was a number.
    pub fn value(&self) -> Option<f64> {
        self.buckets.last().map(|bucket| bucket.value)
    }

    /// The value at a step or before it, for a scrubbed run (LT-12): exact
    /// while a bucket holds one value, else its bucket's last one.
    pub fn at(&self, step: u64) -> Option<f64> {
        let after = self.buckets.partition_point(|bucket| bucket.first <= step);
        Some(self.buckets[after.checked_sub(1)?].value)
    }
}

/// One thing two runs were started with and that is not the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// `model`, `seed`, `param rate`, `data x`, `environment julia`.
    pub what: String,
    pub left: Option<String>,
    pub right: Option<String>,
}

/// What the two runs do not have in common, of all that can change a result.
pub fn differences(left: &Run, right: &Run) -> Vec<Difference> {
    fn facts(run: &Run) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        all.insert("kind".into(), run.kind.clone());
        all.extend(run.model.iter().map(|v| ("model".into(), v.clone())));
        all.extend(run.seed.iter().map(|v| ("seed".into(), v.to_string())));
        all.extend(
            run.params
                .iter()
                .map(|(name, v)| (format!("param {name}"), v.to_string())),
        );
        all.extend(
            run.environment
                .iter()
                .map(|(name, v)| (format!("environment {name}"), v.clone())),
        );
        all.extend(run.data.iter().map(|b| {
            let read = b
                .digest
                .as_ref()
                .map(|d| format!(" @{d}"))
                .unwrap_or_default();
            (
                format!("data {}", b.name),
                format!("{}: {}{read}", b.source, b.query),
            )
        }));
        all
    }
    let (left, right) = (facts(left), facts(right));
    let names: BTreeSet<_> = left.keys().chain(right.keys()).collect();
    names
        .into_iter()
        .filter(|name| left.get(*name) != right.get(*name))
        .map(|name| Difference {
            what: name.clone(),
            left: left.get(name).cloned(),
            right: right.get(name).cloned(),
        })
        .collect()
}

/// The key of a session's heads; in front of each key of its runs.
pub fn session_key(session: &str) -> Key {
    Key::new().str(session)
}

/// The key of a run's head; in front of the keys of its steps and series.
pub fn run_key(session: &str, id: RunId) -> Key {
    session_key(session).u128(id.0)
}

/// The heads among scanned entries, newest first. One that cannot be read (a
/// newer build's) is left out, not a reason to show none.
pub fn heads(entries: &Entries) -> Vec<Run> {
    let newest_first = entries.iter().rev();
    newest_first
        .filter_map(|(_, value)| crate::decode(value).ok())
        .collect()
}

/// A run's steps among the entries scanned under its key, by their number.
pub fn steps(run: &Key, entries: &Entries) -> Vec<(u64, Step)> {
    let read = |(key, value): &(Vec<u8>, Vec<u8>)| {
        let n = Key::reader(&key[run.as_bytes().len()..]).u64()?;
        Some((n, crate::decode(value).ok()?))
    };
    entries.iter().filter_map(read).collect()
}

/// A run's series among the entries scanned under its key, by their name.
pub fn series(run: &Key, entries: &Entries) -> BTreeMap<String, Series> {
    let read = |(key, value): &(Vec<u8>, Vec<u8>)| {
        let name = Key::reader(&key[run.as_bytes().len()..]).str()?;
        Some((name, crate::decode(value).ok()?))
    };
    entries.iter().filter_map(read).collect()
}

/// Ends an open run and its open steps, and what that writes.
pub fn end(
    session: &str,
    run: &mut Run,
    steps: Vec<(u64, Step)>,
    status: RunStatus,
    ended_ms: u64,
) -> Batch {
    let mut batch = Batch::new();
    let key = run_key(session, run.id);
    for (n, mut step) in steps {
        if step.status == RunStatus::Running {
            step.status = match &status {
                // the run is over and this step never said that it was
                RunStatus::Done => RunStatus::Lost,
                other => other.clone(),
            };
            step.ended_ms = Some(ended_ms);
            batch = put_in(batch, &key.clone().u64(n), &step);
        }
    }
    run.status = status;
    run.ended_ms = Some(ended_ms);
    put_in(batch, &key, run)
}

/// Which runs go when the newest `keep` stay, with those that are pinned or
/// running and those that a run kept was derived from.
pub fn surplus(runs: &[Run], keep: usize) -> Vec<RunId> {
    let by_id: BTreeMap<_, _> = runs.iter().map(|run| (run.id, run)).collect();
    let mut kept = BTreeSet::new();
    for (n, run) in by_id.values().rev().enumerate() {
        if n < keep || run.pinned || run.status == RunStatus::Running {
            let mut next = Some(run.id);
            while let Some(run) = next.and_then(|id| by_id.get(&id)) {
                if !kept.insert(run.id) {
                    break;
                }
                next = run.derived_from;
            }
        }
    }
    by_id.into_keys().filter(|id| !kept.contains(id)).collect()
}

/// The runs of one session (ADR-0025) in a store.
#[derive(Clone, Copy)]
pub struct Runs<'a> {
    store: &'a dyn StateStore,
    session: &'a str,
}

impl<'a> Runs<'a> {
    pub fn new(store: &'a dyn StateStore, session: &'a str) -> Self {
        Self { store, session }
    }

    fn scan(&self, table: &str, under: &Key) -> Result<Entries, StateError> {
        self.store.scan(table, under.as_bytes())
    }

    fn of(&self, id: RunId) -> Key {
        run_key(self.session, id)
    }

    /// Writes a head, new or changed.
    pub fn put(&self, run: &Run) -> Result<(), StateError> {
        Typed::new(self.store).put(&self.of(run.id), run)
    }

    pub fn get(&self, id: RunId) -> Result<Option<Run>, StateError> {
        Typed::new(self.store).get(&self.of(id))
    }

    /// The heads, newest first ([`heads`]).
    pub fn list(&self) -> Result<Vec<Run>, StateError> {
        Ok(heads(&self.scan(tables::RUNS, &session_key(self.session))?))
    }

    /// Ends a run that is still running, and with it its open steps; how a
    /// run ended is not changed afterwards. Whether it did so.
    pub fn finish(&self, id: RunId, status: RunStatus, now_ms: u64) -> Result<bool, StateError> {
        let Some(mut run) = self.get(id)? else {
            return Ok(false);
        };
        if run.status != RunStatus::Running {
            return Ok(false);
        }
        let batch = end(self.session, &mut run, self.steps(id)?, status, now_ms);
        self.store.write(batch)?;
        Ok(true)
    }

    pub fn put_step(&self, id: RunId, n: u64, step: &Step) -> Result<(), StateError> {
        Typed::new(self.store).put(&self.of(id).u64(n), step)
    }

    /// The steps by their number, in its order.
    pub fn steps(&self, id: RunId) -> Result<Vec<(u64, Step)>, StateError> {
        let key = self.of(id);
        Ok(steps(&key, &self.scan(tables::RUN_STEPS, &key)?))
    }

    pub fn put_series(&self, id: RunId, name: &str, series: &Series) -> Result<(), StateError> {
        Typed::new(self.store).put(&self.of(id).str(name), series)
    }

    pub fn series(&self, id: RunId) -> Result<BTreeMap<String, Series>, StateError> {
        let key = self.of(id);
        Ok(series(&key, &self.scan(tables::RUN_SERIES, &key)?))
    }

    /// Deletes a run with its steps and series. Its files stay: they are the
    /// user's.
    pub fn delete(&self, id: RunId) -> Result<(), StateError> {
        let run = self.of(id);
        let mut batch = Batch::new().delete(tables::RUNS, run.as_bytes());
        for table in PARTS {
            for (key, _) in self.scan(table, &run)? {
                batch = batch.delete(table, key);
            }
        }
        self.store.write(batch)
    }

    /// Deletes the [`surplus`]. The ids of the runs that went.
    pub fn prune(&self, keep: usize) -> Result<Vec<RunId>, StateError> {
        let gone = surplus(&self.list()?, keep);
        for id in &gone {
            self.delete(*id)?;
        }
        Ok(gone)
    }
}

/// The tables with the parts of a run besides its head.
pub const PARTS: [&str; 2] = [tables::RUN_STEPS, tables::RUN_SERIES];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryStore;
    use serde_json::json;

    fn run(ms: u64) -> Run {
        Run::new(RunId::new(ms, 7), "rxinfer", "chain", "p1")
    }

    #[test]
    fn a_run_is_kept_with_its_steps_and_series_and_goes_with_them() {
        let store = MemoryStore::default();
        let runs = Runs::new(&store, "default");
        let mut first = run(1000);
        first.params.insert("rate".into(), json!(0.1));
        first.from = Some(("folder:x".into(), "chain.flow".into()));
        runs.put(&first).unwrap();
        runs.put(&run(2000)).unwrap();
        for n in [10, 2] {
            runs.put_step(first.id, n, &Step::new("load", 1000))
                .unwrap();
        }
        let mut loss = Series::default();
        loss.push(0, 2.5);
        runs.put_series(first.id, "loss", &loss).unwrap();

        assert_eq!(runs.get(first.id).unwrap(), Some(first.clone()));
        let newest: Vec<_> = runs
            .list()
            .unwrap()
            .iter()
            .map(|r| r.id.started_ms())
            .collect();
        assert_eq!(newest, [2000, 1000]);
        let steps: Vec<_> = runs.steps(first.id).unwrap().iter().map(|s| s.0).collect();
        assert_eq!(steps, [2, 10]);
        assert_eq!(runs.series(first.id).unwrap()["loss"], loss);
        // another session sees none of it
        assert!(Runs::new(&store, "default2").list().unwrap().is_empty());

        runs.delete(first.id).unwrap();
        assert_eq!(runs.list().unwrap().len(), 1);
        for table in [tables::RUN_STEPS, tables::RUN_SERIES] {
            assert!(store.scan(table, b"").unwrap().is_empty());
        }
    }

    #[test]
    fn a_run_ends_once_and_its_open_steps_with_it() {
        let store = MemoryStore::default();
        let runs = Runs::new(&store, "s");
        let id = run(1).id;
        assert!(!runs.finish(id, RunStatus::Done, 5).unwrap(), "no such run");
        runs.put(&run(1)).unwrap();
        let mut done = Step::new("a", 1);
        done.status = RunStatus::Done;
        runs.put_step(id, 0, &done).unwrap();
        runs.put_step(id, 1, &Step::new("b", 2)).unwrap();
        let failed = RunStatus::Failed {
            message: "no".into(),
        };
        assert!(runs.finish(id, failed.clone(), 9).unwrap());
        assert!(!runs.finish(id, RunStatus::Done, 10).unwrap());
        let ended = runs.get(id).unwrap().unwrap();
        assert_eq!((ended.status, ended.ended_ms), (failed.clone(), Some(9)));
        let steps = runs.steps(id).unwrap();
        assert_eq!(steps[0].1, done);
        assert_eq!(
            (&steps[1].1.status, steps[1].1.ended_ms),
            (&failed, Some(9))
        );
    }

    #[test]
    fn a_run_nobody_writes_any_more_is_silent() {
        let mut run = run(1000);
        assert!(!run.is_silent(1000 + SILENT_MS));
        assert!(run.is_silent(1001 + SILENT_MS));
        run.seen_ms = Some(5000);
        assert!(!run.is_silent(1001 + SILENT_MS));
        run.status = RunStatus::Done;
        assert!(!run.is_silent(u64::MAX));
    }

    #[test]
    fn pruning_keeps_the_newest_the_pinned_and_what_they_come_from() {
        let store = MemoryStore::default();
        let runs = Runs::new(&store, "s");
        for ms in 1..=6 {
            let mut run = run(ms);
            run.status = RunStatus::Done;
            run.pinned = ms == 3;
            run.derived_from = (ms == 6).then(|| RunId::new(1, 7));
            runs.put(&run).unwrap();
        }
        let mut open = run(2);
        open.status = RunStatus::Running;
        runs.put(&open).unwrap();
        runs.put_step(RunId::new(4, 7), 0, &Step::new("a", 4))
            .unwrap();
        let gone = runs.prune(1).unwrap();
        assert_eq!(gone, [RunId::new(4, 7), RunId::new(5, 7)]);
        assert!(store.scan(tables::RUN_STEPS, b"").unwrap().is_empty());
        assert!(runs.prune(1).unwrap().is_empty());
    }

    #[test]
    fn a_long_series_stays_small_and_keeps_its_spikes() {
        let mut series = Series::default();
        let n = 1_000_000u64;
        for step in 0..n {
            series.push(
                step,
                if step == 123_456 {
                    99.0
                } else {
                    (step % 10) as f64
                },
            );
        }
        assert!(series.buckets.len() <= SERIES_BUCKETS);
        assert!(series.buckets.len() > SERIES_BUCKETS / 2 - 1);
        assert_eq!(series.buckets.iter().map(|b| b.count).sum::<u64>(), n);
        assert!(series
            .buckets
            .windows(2)
            .all(|w| w[0].last + 1 == w[1].first));
        assert_eq!(series.buckets.iter().filter(|b| b.max == 99.0).count(), 1);
        assert_eq!(series.value(), Some(9.0));
    }

    #[test]
    fn a_series_is_read_at_a_step_and_says_where_it_went_wrong() {
        let mut series = Series::default();
        assert_eq!(series.at(3), None);
        for (step, value) in [(2, 1.0), (4, 2.0), (6, f64::NAN), (8, f64::INFINITY)] {
            series.push(step, value);
        }
        assert_eq!(
            [1, 2, 3, 4, 100].map(|s| series.at(s)),
            [None, Some(1.0), Some(1.0), Some(2.0), Some(2.0)]
        );
        assert_eq!((series.first_bad, series.bad), (Some(6), 2));
        // JSON has no NaN: what is stored is what is read
        assert_eq!(
            crate::decode::<Series>(&crate::encode(&series)).unwrap(),
            series
        );
    }

    #[test]
    fn a_log_keeps_its_end_and_whole_characters() {
        let mut step = Step::new("a", 0);
        step.say(&"猫".repeat(LOG_BYTES));
        step.say("end");
        assert!(step.log.len() <= LOG_BYTES && step.log.len() > LOG_BYTES - 4);
        assert!(step.log.starts_with('猫') && step.log.ends_with("end"));
        assert_eq!(
            step.log_dropped as usize + step.log.len(),
            LOG_BYTES * 3 + 3
        );
    }

    #[test]
    fn two_runs_differ_in_what_they_were_started_with() {
        let (mut a, mut b) = (run(1), run(2));
        assert!(differences(&a, &b).is_empty());
        a.seed = Some(1);
        a.params.insert("rate".into(), json!(0.1));
        b.params.insert("rate".into(), json!(0.2));
        b.outputs.push(Output {
            name: "x".into(),
            kind: "table".into(),
            path: "x".into(),
            digest: None,
        });
        let bind = |digest: &str| Binding {
            name: "y".into(),
            source: "db".into(),
            query: "q".into(),
            digest: Some(digest.into()),
        };
        a.data.push(bind("1"));
        b.data.push(bind("2"));
        let found = differences(&a, &b);
        let names: Vec<_> = found.iter().map(|d| d.what.as_str()).collect();
        assert_eq!(names, ["data y", "param rate", "seed"]);
        assert_eq!(
            (found[2].left.as_deref(), &found[2].right),
            (Some("1"), &None)
        );
    }
}
