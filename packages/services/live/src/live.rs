//! The recent steps of a run: a window with a state before it, so that every
//! step in the window can be shown again.

use crate::{Ending, Message, Number, Start, Step, VERSION};
use moonkale_state::runs::Output;
use std::collections::{BTreeMap, VecDeque};

/// How a message begins.
pub(crate) const TAG: &[u8] = br#"{"moonkale":"#;
/// The longest line that is read; a longer one is skipped.
pub const LINE_BYTES: usize = 1 << 20;
/// The most steps kept to go back to.
pub const WINDOW_STEPS: usize = 4096;
/// The most bytes of lines those steps came from. In memory they are several
/// times as large.
pub const WINDOW_BYTES: usize = 8 << 20;
/// The most values the state holds; a new name beyond it is dropped.
pub const KEYS: usize = 200_000;
/// The most files a run names.
pub const OUTPUTS: usize = 1000;
/// The longest name of a value, a block or an edge.
pub const NAME_BYTES: usize = 256;

type Group = BTreeMap<String, BTreeMap<String, Number>>;

/// The state of a run at one step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    pub scalars: BTreeMap<String, Number>,
    pub nodes: Group,
    pub edges: Group,
    count: usize,
}

impl Values {
    /// How many numbers it holds.
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(crate) fn apply(&mut self, step: &Step) {
        for (name, value) in &step.scalars {
            self.count += self.scalars.insert(name.clone(), *value).is_none() as usize;
        }
        for (into, from) in [
            (&mut self.nodes, &step.nodes),
            (&mut self.edges, &step.edges),
        ] {
            for (id, fields) in from {
                let known = into.entry(id.clone()).or_default();
                for (name, value) in fields {
                    self.count += known.insert(name.clone(), *value).is_none() as usize;
                }
            }
        }
    }

    /// Takes out of `step` what may not come in; how many values that were.
    fn refuse(&self, step: &mut Step) -> usize {
        let mut free = KEYS.saturating_sub(self.count);
        let mut refused = 0;
        let mut fits = |known: bool, name: &str| {
            let fits = known || name.len() <= NAME_BYTES && free > 0;
            free -= (fits && !known) as usize;
            refused += !fits as usize;
            fits
        };
        step.scalars
            .retain(|name, _| fits(self.scalars.contains_key(name), name));
        for (have, new) in [
            (&self.nodes, &mut step.nodes),
            (&self.edges, &mut step.edges),
        ] {
            new.retain(|id, fields| {
                let known = have.get(id);
                fields.retain(|name, _| {
                    let is_known = known.is_some_and(|k| k.contains_key(name));
                    fits(is_known, if id.len() > NAME_BYTES { id } else { name })
                });
                !fields.is_empty()
            });
        }
        refused
    }
}

/// What a line did, for whoever draws or records the run.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Started,
    /// What came in, without what was refused.
    Step(Step),
    Log(String),
    Output(Output),
    Ended(Ending),
}

/// A run that sends lines.
#[derive(Default)]
pub struct Live {
    /// The unfinished line.
    line: Vec<u8>,
    /// The rest of a line that was too long is skipped.
    skipping: bool,
    start: Option<Start>,
    end: Option<Ending>,
    /// The state before the first step of the window, and at the newest one.
    before: Values,
    now: Values,
    outputs: Vec<Output>,
    window: VecDeque<(Step, usize)>,
    bytes: usize,
    refused_lines: u64,
    refused_values: u64,
    last_refusal: Option<String>,
}

impl Live {
    pub fn new() -> Self {
        Self::default()
    }

    /// The files it said it wrote, by their paths from where it runs.
    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }

    /// Takes what arrived, cut anywhere, and says what it did.
    pub fn feed(&mut self, mut bytes: &[u8]) -> Vec<Change> {
        let mut changes = Vec::new();
        while !bytes.is_empty() {
            let end = bytes.iter().position(|b| *b == b'\n');
            let part = &bytes[..end.unwrap_or(bytes.len())];
            if !self.skipping {
                if self.line.len() + part.len() > LINE_BYTES {
                    self.skipping = true;
                    self.line = Vec::new();
                    self.refuse("a line is longer than 1 MiB");
                } else {
                    self.line.extend_from_slice(part);
                }
            }
            let Some(end) = end else { break };
            bytes = &bytes[end + 1..];
            if !std::mem::take(&mut self.skipping) {
                let line = std::mem::take(&mut self.line);
                changes.extend(self.line(&line));
            }
        }
        changes
    }

    /// The stream is over: an unfinished line is read, as far as it goes.
    pub fn close(&mut self) -> Vec<Change> {
        let line = std::mem::take(&mut self.line);
        if line.is_empty() {
            return Vec::new();
        }
        self.line(&line)
    }

    fn refuse(&mut self, why: impl Into<String>) {
        self.refused_lines += 1;
        self.last_refusal = Some(why.into());
    }

    /// A program prints other things too; they are its log. What it printed
    /// without a line's end (a progress bar) stands before a message.
    fn line(&mut self, line: &[u8]) -> Vec<Change> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let at = line.windows(TAG.len()).position(|part| part == TAG);
        let (text, message) = line.split_at(at.unwrap_or(line.len()));
        let log = (at.is_none() || !text.is_empty())
            .then(|| Change::Log(String::from_utf8_lossy(text).into_owned()));
        let change = at.and_then(|_| self.message(message));
        log.into_iter().chain(change).collect()
    }

    fn message(&mut self, line: &[u8]) -> Option<Change> {
        let message = match serde_json::from_slice(line) {
            Ok(message) => message,
            Err(error) => {
                self.refuse(error.to_string());
                return None;
            }
        };
        if self.end.is_some() {
            self.refuse("the run is over");
            return None;
        }
        match (message, &self.start) {
            (Message::Log { text }, _) => Some(Change::Log(text)),
            (Message::Start(start), None) if start.v <= VERSION => {
                self.start = Some(start);
                Some(Change::Started)
            }
            (Message::Start(start), None) => {
                self.refuse(format!("version {} is newer than this Moonkale", start.v));
                None
            }
            (Message::Start(_), Some(_)) => {
                self.refuse("a second start");
                None
            }
            (_, None) => {
                self.refuse("a message before the start");
                None
            }
            (Message::Output(output), _) => {
                // The same path written again is the newer file.
                self.outputs.retain(|o| o.path != output.path);
                if self.outputs.len() < OUTPUTS {
                    self.outputs.push(output.clone());
                }
                Some(Change::Output(output))
            }
            (Message::End(end), _) => {
                self.end = Some(end.clone());
                Some(Change::Ended(end))
            }
            (Message::Step(step), _) => self.step(step, line.len()),
        }
    }

    fn step(&mut self, mut step: Step, bytes: usize) -> Option<Change> {
        if let Some(last) = self.last_step().filter(|last| step.n < *last) {
            self.refuse(format!("step {} after step {last}", step.n));
            return None;
        }
        self.refused_values += self.now.refuse(&mut step) as u64;
        self.now.apply(&step);
        self.window.push_back((step.clone(), bytes));
        self.bytes += bytes;
        while self.window.len() > WINDOW_STEPS || self.bytes > WINDOW_BYTES {
            let Some((old, size)) = self.window.pop_front() else {
                break;
            };
            self.before.apply(&old);
            self.bytes -= size;
        }
        Some(Change::Step(step))
    }

    pub fn start(&self) -> Option<&Start> {
        self.start.as_ref()
    }

    pub fn end(&self) -> Option<&Ending> {
        self.end.as_ref()
    }

    /// The state at the newest step.
    pub fn now(&self) -> &Values {
        &self.now
    }

    pub fn last_step(&self) -> Option<u64> {
        self.window.back().map(|(step, _)| step.n)
    }

    /// The oldest step that [`Live::at`] can still show.
    pub fn first_step(&self) -> Option<u64> {
        self.window.front().map(|(step, _)| step.n)
    }

    /// The state at a step or the last one before it; `None` before the window.
    pub fn at(&self, n: u64) -> Option<Values> {
        if n < self.first_step()? {
            return None;
        }
        if n >= self.last_step()? {
            return Some(self.now.clone());
        }
        let mut values = self.before.clone();
        for (step, _) in self.window.iter().take_while(|(step, _)| step.n <= n) {
            values.apply(step);
        }
        Some(values)
    }

    /// The steps that can still be gone back to, oldest first, as they came.
    pub(crate) fn steps(&self) -> impl Iterator<Item = &Step> {
        self.window.iter().map(|(step, _)| step)
    }

    /// Lines and values that could not be used, and why the last line was not.
    pub fn refused(&self) -> (u64, u64, Option<&str>) {
        (
            self.refused_lines,
            self.refused_values,
            self.last_refusal.as_deref(),
        )
    }
}
