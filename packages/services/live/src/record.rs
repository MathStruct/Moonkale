//! A run's record while it runs: written at most once a second (ADR-0026).

use crate::{Change, Number, Start};
use moonkale_state::runs::{run_key, Output, Run, RunId, RunStatus, Series, Step, SEEN_EVERY_MS};
use moonkale_state::{put_in, Batch, Op};
use std::collections::{BTreeMap, BTreeSet};

/// The least time between two writes, in milliseconds.
pub const EVERY_MS: u64 = 1000;
/// The most that is written on average, in bytes a millisecond (256 KB/s): a
/// record with many long series is written less often, for a store behind a
/// server.
const BYTES_PER_MS: u64 = 256;
/// The most series a record keeps. The run's own numbers have half of them
/// to themselves; the numbers of nodes come as long as there is room.
pub const SERIES: usize = 64;
/// The most outputs a record names.
const OUTPUTS: usize = 1000;

/// The head of the record of a run, from what it said when it started: what
/// two runs are compared by. It has no id and no writer yet.
pub fn head(start: &Start) -> Run {
    let title = if start.title.is_empty() {
        &start.kind
    } else {
        &start.title
    };
    let mut run = Run::new(RunId(0), &start.kind, title, "");
    run.model = start.model.clone();
    run.params = start.params.clone();
    run.environment = start.environment.clone();
    run.seed = start.seed;
    run
}

pub struct Recorder {
    run: Run,
    log: Step,
    series: BTreeMap<String, Series>,
    changed: BTreeSet<String>,
    head_changed: bool,
    log_changed: bool,
    /// When the last write was, and when the next may be.
    written_ms: u64,
    next_ms: u64,
    /// Numbers of nodes among the series.
    nodes: usize,
    left_out: BTreeSet<String>,
}

impl Recorder {
    /// A record for a run that has started. `process` names the window that
    /// writes it; `from` the source and document it was started from.
    pub fn new(
        id: RunId,
        start: &Start,
        process: &str,
        from: Option<(String, String)>,
        now_ms: u64,
    ) -> Self {
        let mut run = head(start);
        run.id = id;
        run.process = process.into();
        run.from = from;
        Self {
            run,
            log: Step::new("", now_ms),
            series: BTreeMap::new(),
            changed: BTreeSet::new(),
            head_changed: true,
            log_changed: false,
            written_ms: 0,
            next_ms: 0,
            nodes: 0,
            left_out: BTreeSet::new(),
        }
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    pub fn series(&self) -> &BTreeMap<String, Series> {
        &self.series
    }

    /// How many numbers the record has no room for (counted up to 1000).
    pub fn left_out(&self) -> usize {
        self.left_out.len()
    }

    /// Takes what the run did; nothing after its end.
    pub fn take(&mut self, change: &Change, now_ms: u64) {
        if self.is_over() {
            return;
        }
        match change {
            Change::Started => {}
            Change::Ended(end) if end.ok => self.close(RunStatus::Done, now_ms),
            Change::Ended(end) => {
                let message = end.message.clone();
                self.close(RunStatus::Failed { message }, now_ms);
            }
            Change::Log(text) => {
                self.log.say(text);
                self.log.say("\n");
                self.log_changed = true;
            }
            Change::Output(output) => self.output(output),
            Change::Step(step) => {
                for (name, value) in &step.scalars {
                    self.push(name.clone(), step.n, *value, false);
                }
                for (id, fields) in &step.nodes {
                    for (field, value) in fields {
                        self.push(format!("{id}.{field}"), step.n, *value, true);
                    }
                }
                // Messages on edges are in the window only.
            }
        }
    }

    fn output(&mut self, output: &Output) {
        // The same path written again is the newer file.
        self.run.outputs.retain(|o| o.path != output.path);
        if self.run.outputs.len() < OUTPUTS {
            self.run.outputs.push(output.clone());
        }
        self.head_changed = true;
    }

    fn push(&mut self, name: String, n: u64, value: Number, node: bool) {
        if !self.series.contains_key(&name) {
            let full = self.series.len() >= SERIES || node && self.nodes >= SERIES / 2;
            if full {
                if self.left_out.len() < 1000 {
                    self.left_out.insert(name);
                }
                return;
            }
            self.nodes += node as usize;
        }
        self.series
            .entry(name.clone())
            .or_default()
            .push(n, value.0);
        self.changed.insert(name);
    }

    /// How the run ended, if it did not say so itself: cancelled by the user,
    /// or lost, when it stopped without a word. The first word counts.
    pub fn close(&mut self, status: RunStatus, now_ms: u64) {
        if self.is_over() {
            return;
        }
        if !self.log.log.is_empty() {
            self.log.status = status.clone();
            self.log.ended_ms = Some(now_ms);
            self.log_changed = true;
        }
        self.run.status = status;
        self.run.ended_ms = Some(now_ms);
        self.head_changed = true;
        // The end does not wait for its turn.
        self.next_ms = 0;
    }

    pub fn is_over(&self) -> bool {
        self.run.status != RunStatus::Running
    }

    /// Whether [`Recorder::write`] has given out everything.
    pub fn is_written(&self) -> bool {
        !self.head_changed && !self.log_changed && self.changed.is_empty()
    }

    /// What to write now, if it is time and there is something: what changed,
    /// or every half a minute that the run is still there.
    pub fn write(&mut self, session: &str, now_ms: u64) -> Option<Batch> {
        let silent = !self.is_over() && now_ms.saturating_sub(self.written_ms) >= SEEN_EVERY_MS;
        if now_ms < self.next_ms || self.is_written() && !silent {
            return None;
        }
        self.run.seen_ms = Some(now_ms);
        let key = run_key(session, self.run.id);
        let mut batch = put_in(Batch::new(), &key, &self.run);
        if self.log_changed {
            batch = put_in(batch, &key.clone().u64(0), &self.log);
        }
        for name in &self.changed {
            batch = put_in(batch, &key.clone().str(name), &self.series[name]);
        }
        let bytes = batch.ops.iter().map(|op| match op {
            Op::Put { value, .. } => value.len() as u64,
            Op::Delete { .. } => 0,
        });
        self.written_ms = now_ms;
        self.next_ms = now_ms + EVERY_MS.max(bytes.sum::<u64>() / BYTES_PER_MS);
        (self.head_changed, self.log_changed) = (false, false);
        self.changed.clear();
        Some(batch)
    }

    /// The last batch did not arrive: everything is written again.
    pub fn write_again(&mut self, now_ms: u64) {
        self.head_changed = true;
        self.log_changed = !self.log.log.is_empty();
        self.changed = self.series.keys().cloned().collect();
        self.next_ms = now_ms + 5 * EVERY_MS;
    }
}
