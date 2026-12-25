//! A run's record while it runs: written at most once a second (ADR-0026).

use crate::{Change, Number, Start};
use moonkale_state::runs::{Output, Run, RunId, RunStatus, Runs, Series, Step};
use moonkale_state::StateError;
use std::collections::{BTreeMap, BTreeSet};

/// The least time between two writes, in milliseconds.
pub const EVERY_MS: u64 = 1000;
/// The most series a record keeps. The run's own numbers have half of them
/// to themselves; the numbers of nodes come as long as there is room.
pub const SERIES: usize = 64;
/// The most outputs a record names.
const OUTPUTS: usize = 1000;

pub struct Recorder {
    run: Run,
    log: Step,
    series: BTreeMap<String, Series>,
    changed: BTreeSet<String>,
    head_changed: bool,
    log_changed: bool,
    written_ms: Option<u64>,
    /// Numbers of nodes among the series.
    nodes: usize,
    left_out: BTreeSet<String>,
}

impl Recorder {
    /// A record for a run that has started. `process` is what
    /// [`Runs::mark_lost`] looks for after a crash; `from` the source and
    /// document it was started from.
    pub fn new(
        id: RunId,
        start: &Start,
        process: &str,
        from: Option<(String, String)>,
        now_ms: u64,
    ) -> Self {
        let title = if start.title.is_empty() {
            &start.kind
        } else {
            &start.title
        };
        let mut run = Run::new(id, &start.kind, title, process);
        run.from = from;
        run.model = start.model.clone();
        run.params = start.params.clone();
        run.environment = start.environment.clone();
        run.seed = start.seed;
        Self {
            run,
            log: Step::new("", now_ms),
            series: BTreeMap::new(),
            changed: BTreeSet::new(),
            head_changed: true,
            log_changed: false,
            written_ms: None,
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

    pub fn take(&mut self, change: &Change) {
        match change {
            Change::Started | Change::Ended(_) => {}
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

    /// Writes what changed when the last write is a second ago. Whether it wrote.
    pub fn write(&mut self, runs: &Runs, now_ms: u64) -> Result<bool, StateError> {
        let due = self
            .written_ms
            .is_none_or(|last| now_ms.saturating_sub(last) >= EVERY_MS);
        if !due || !(self.head_changed || self.log_changed || !self.changed.is_empty()) {
            return Ok(false);
        }
        self.flush(runs)?;
        self.written_ms = Some(now_ms);
        Ok(true)
    }

    fn flush(&mut self, runs: &Runs) -> Result<(), StateError> {
        if self.head_changed {
            runs.put(&self.run)?;
            self.head_changed = false;
        }
        if self.log_changed {
            runs.put_step(self.run.id, 0, &self.log)?;
            self.log_changed = false;
        }
        while let Some(name) = self.changed.first().cloned() {
            runs.put_series(self.run.id, &name, &self.series[&name])?;
            self.changed.remove(&name);
        }
        Ok(())
    }

    /// Writes the rest and how it ended: as it said itself, else `otherwise`
    /// (cancelled by the user; lost, when it stopped without a word).
    pub fn finish(
        &mut self,
        end: Option<&crate::Ending>,
        otherwise: RunStatus,
        runs: &Runs,
        now_ms: u64,
    ) -> Result<(), StateError> {
        let status = match end {
            Some(end) if end.ok => RunStatus::Done,
            Some(end) => RunStatus::Failed {
                message: end.message.clone(),
            },
            None => otherwise,
        };
        if !self.log.log.is_empty() {
            self.log.status = status.clone();
            self.log.ended_ms = Some(now_ms);
            self.log_changed = true;
        }
        self.flush(runs)?;
        if runs.finish(self.run.id, status.clone(), now_ms)? {
            self.run.status = status;
            self.run.ended_ms = Some(now_ms);
        }
        Ok(())
    }
}
