//! The runs that Moonkale sees at the moment: found in the output of its
//! terminals ([`Tap`]), shown by whoever asks ([`LiveRuns`]).

use crate::live::{LINE_BYTES, TAG};
use crate::{Change, Live, Past, Start};
use moonkale_state::runs::RunId;
use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

/// The most runs kept; the oldest goes, one that is over before one that is not.
pub const RUNS: usize = 4;

/// How a run stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Failed(String),
    /// Its output stopped without a word, or another run began in its terminal.
    Lost,
}

/// What a run did, for whoever keeps its record ([`LiveRuns::news`]).
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Started(Start),
    Did(Change),
    /// It stopped without a word.
    Lost,
}

/// A run as a list names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: u64,
    pub title: String,
    pub state: State,
    /// The terminal it was found in, if the tap said ([`LiveRuns::tap_of`]).
    pub terminal: Option<u64>,
}

struct Held {
    id: u64,
    terminal: Option<u64>,
    live: Live,
    lost: bool,
}

impl Held {
    fn state(&self) -> State {
        match self.live.end() {
            Some(end) if end.ok => State::Done,
            Some(end) => State::Failed(end.message.clone()),
            None if self.lost => State::Lost,
            None => State::Running,
        }
    }
}

/// The most runs whose cursor is remembered.
const CURSORS: usize = 16;

/// A run whose step can be gone back to: one seen in a terminal, or a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKey {
    Live(u64),
    Past(RunId),
}

/// The places a recorded run can be put to be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The one that is shown.
    Shown,
    /// The one it is compared with.
    Compared,
}

#[derive(Default)]
struct Inner {
    runs: Vec<Held>,
    last: u64,
    version: u64,
    waiting: Vec<Waker>,
    /// What happened since [`LiveRuns::news`] was last asked, while somebody
    /// keeps records.
    news: Option<Vec<(u64, News)>>,
    /// The recorded runs put into each [`Slot`], with when they were.
    past: [Option<(u64, Rc<Past>)>; 2],
    /// The step each run was gone back to, oldest first; a run without one
    /// is followed.
    cursors: Vec<(RunKey, u64)>,
    puts: u64,
}

impl Inner {
    fn tell(&mut self, id: u64, news: impl IntoIterator<Item = News>) {
        if let Some(all) = &mut self.news {
            all.extend(news.into_iter().map(|news| (id, news)));
        }
    }

    fn begin(&mut self, terminal: Option<u64>) -> u64 {
        if self.runs.len() >= RUNS {
            let over = self.runs.iter().position(|r| r.state() != State::Running);
            let gone = self.runs.remove(over.unwrap_or(0));
            if gone.state() == State::Running {
                self.tell(gone.id, [News::Lost]);
            }
        }
        self.last += 1;
        self.runs.push(Held {
            id: self.last,
            terminal,
            live: Live::new(),
            lost: false,
        });
        self.last
    }

    /// Something is new: whoever waits looks again.
    fn changed(&mut self) -> Vec<Waker> {
        self.version += 1;
        std::mem::take(&mut self.waiting)
    }
}

/// The runs of this window; a clone is the same list.
#[derive(Clone, Default)]
pub struct LiveRuns(Rc<RefCell<Inner>>);

impl LiveRuns {
    /// For the output of one terminal.
    pub fn tap(&self) -> Tap {
        Tap {
            runs: self.clone(),
            line: Vec::new(),
            skipping: false,
            terminal: None,
            current: None,
        }
    }

    /// As [`LiveRuns::tap`], for a terminal whose runs are to be told apart.
    pub fn tap_of(&self, terminal: u64) -> Tap {
        let mut tap = self.tap();
        tap.terminal = Some(terminal);
        tap
    }

    /// The runs, newest first.
    pub fn list(&self) -> Vec<Seen> {
        let inner = self.0.borrow();
        let seen = inner.runs.iter().rev().filter_map(|run| {
            let start = run.live.start()?;
            let named = !start.title.is_empty();
            Some(Seen {
                id: run.id,
                title: if named { &start.title } else { &start.kind }.clone(),
                state: run.state(),
                terminal: run.terminal,
            })
        });
        seen.collect()
    }

    /// Puts a recorded run where the flows show it, or takes it away. It is
    /// taken out of the other place: a run is not compared with itself.
    pub fn put(&self, slot: Slot, past: Option<Past>) {
        self.change(|inner| {
            inner.puts += 1;
            let puts = inner.puts;
            let id = past.as_ref().map(|past| past.run.id);
            for held in &mut inner.past {
                if held.as_ref().is_some_and(|(_, p)| Some(p.run.id) == id) {
                    *held = None;
                }
            }
            inner.past[slot as usize] = past.map(|past| (puts, Rc::new(past)));
        });
    }

    /// The recorded run in a place, with a number that is higher the later it
    /// was put there.
    pub fn past(&self, slot: Slot) -> Option<(u64, Rc<Past>)> {
        self.0.borrow().past[slot as usize].clone()
    }

    /// Takes a recorded run away from wherever it is: it was deleted.
    pub fn forget(&self, id: RunId) {
        for slot in [Slot::Shown, Slot::Compared] {
            if self.past(slot).is_some_and(|(_, past)| past.run.id == id) {
                self.put(slot, None);
            }
        }
    }

    /// Reads one run; `None` when it is gone.
    pub fn with<R>(&self, id: u64, read: impl FnOnce(&Live) -> R) -> Option<R> {
        let inner = self.0.borrow();
        inner
            .runs
            .iter()
            .find(|run| run.id == id)
            .map(|run| read(&run.live))
    }

    /// The step a run was gone back to; `None` while it is followed. Every
    /// view of the run (its flow, its plot) shows this one (LT-12).
    pub fn cursor(&self, run: RunKey) -> Option<u64> {
        let inner = self.0.borrow();
        inner.cursors.iter().find(|c| c.0 == run).map(|c| c.1)
    }

    /// Goes back to a step of a run, or (`None`) follows it again.
    pub fn set_cursor(&self, run: RunKey, step: Option<u64>) {
        if self.cursor(run) == step {
            return;
        }
        self.change(|inner| {
            inner.cursors.retain(|c| c.0 != run);
            if let Some(step) = step {
                if inner.cursors.len() >= CURSORS {
                    inner.cursors.remove(0);
                }
                inner.cursors.push((run, step));
            }
        });
    }

    /// From now on, or no longer, keeps what happens for [`LiveRuns::news`].
    /// Whoever switches it on must ask for it.
    pub fn keep_news(&self, keep: bool) {
        self.0.borrow_mut().news = keep.then(Vec::new);
    }

    /// What happened since the last time, by the run's id. It has the changes
    /// of a run that [`LiveRuns::list`] no longer holds too.
    pub fn news(&self) -> Vec<(u64, News)> {
        let mut inner = self.0.borrow_mut();
        inner.news.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Goes up with every change.
    pub fn version(&self) -> u64 {
        self.0.borrow().version
    }

    /// Waits until there is something newer than the version `seen`.
    pub async fn changed(&self, seen: u64) -> u64 {
        std::future::poll_fn(|context| {
            let mut inner = self.0.borrow_mut();
            if inner.version != seen {
                return Poll::Ready(inner.version);
            }
            if !inner.waiting.iter().any(|w| w.will_wake(context.waker())) {
                inner.waiting.push(context.waker().clone());
            }
            Poll::Pending
        })
        .await
    }

    fn change(&self, change: impl FnOnce(&mut Inner)) {
        let waiting = {
            let mut inner = self.0.borrow_mut();
            change(&mut inner);
            inner.changed()
        };
        waiting.into_iter().for_each(Waker::wake);
    }
}

/// Listens to one terminal, in which several runs may follow each other.
/// Only lines with a message are kept; the rest is the terminal's to show.
pub struct Tap {
    runs: LiveRuns,
    /// The unfinished line.
    line: Vec<u8>,
    skipping: bool,
    terminal: Option<u64>,
    current: Option<u64>,
}

impl Tap {
    /// Takes what the terminal showed, cut anywhere.
    pub fn feed(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let end = bytes.iter().position(|b| *b == b'\n');
            let part = &bytes[..end.unwrap_or(bytes.len())];
            if !self.skipping {
                if self.line.len() + part.len() > LINE_BYTES {
                    self.skipping = true;
                    self.line = Vec::new();
                } else {
                    self.line.extend_from_slice(part);
                }
            }
            let Some(end) = end else { break };
            bytes = &bytes[end + 1..];
            if !std::mem::take(&mut self.skipping) {
                let line = std::mem::take(&mut self.line);
                self.line(line);
            }
        }
    }

    fn line(&mut self, mut line: Vec<u8>) {
        let Some(at) = line.windows(TAG.len()).position(|part| part == TAG) else {
            return;
        };
        line.drain(..at);
        line.push(b'\n');
        if line[TAG.len()..].starts_with(b"\"start\"") {
            // Read it first: a line that is no start ends no run.
            let mut live = Live::new();
            if !live.feed(&line).contains(&Change::Started) {
                return;
            }
            let before = self.current.take();
            self.runs.change(|inner| {
                lose(inner, before);
                let id = inner.begin(self.terminal);
                inner.tell(id, live.start().cloned().map(News::Started));
                if let Some(run) = inner.runs.iter_mut().find(|run| run.id == id) {
                    run.live = live;
                }
                self.current = Some(id);
            });
        } else if let Some(id) = self.current {
            self.runs.change(|inner| {
                if let Some(run) = inner.runs.iter_mut().find(|run| run.id == id) {
                    let changes = run.live.feed(&line);
                    inner.tell(id, changes.into_iter().map(News::Did));
                }
            });
        }
    }
}

fn lose(inner: &mut Inner, id: Option<u64>) {
    let Some(id) = id else { return };
    if let Some(run) = inner.runs.iter_mut().find(|run| run.id == id) {
        run.lost = true;
    }
    // After an end this says nothing new; the recorder knows.
    inner.tell(id, [News::Lost]);
}

/// The terminal is closed or its program is over.
impl Drop for Tap {
    fn drop(&mut self) {
        if let Some(id) = self.current {
            self.runs.change(|inner| lose(inner, Some(id)));
        }
    }
}
