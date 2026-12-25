//! Writes the records of the runs this window sees, for as long as the
//! extension is on.

use crate::keep::{tidy, KEEP};
use crate::{RunsState, L};
use dioxus::prelude::*;
use moonkale_ext_api::workspace::now_ms;
use moonkale_ext_api::{t, Workspace};
use moonkale_live::{LiveRuns, News, Recorder};
use moonkale_state::runs::{RunId, RunStatus};
use std::collections::BTreeMap;
use std::time::Duration;

/// How often it looks what the runs did, while there are any.
const LOOK: Duration = Duration::from_millis(250);
/// After this many writes in a row that failed, a run that is over is given up.
const TRIES: u32 = 10;

struct Open {
    session: String,
    recorder: Recorder,
    /// Its beginning is in the store.
    began: bool,
    failed: u32,
}

impl Open {
    fn is_done(&self) -> bool {
        self.recorder.is_over() && (self.recorder.is_written() || self.failed >= TRIES)
    }
}

/// Nothing to see: the shell mounts it once per window.
#[component]
pub fn Recording(ws: Workspace, state: RunsState) -> Element {
    let runs = use_hook(|| ws.shared_state(LiveRuns::default));
    use_drop({
        let runs = runs.clone();
        move || runs.keep_news(false)
    });
    moonkale_ext_api::crash::use_future(move || record(ws, state, runs.clone()));
    rsx! {}
}

async fn record(mut ws: Workspace, state: RunsState, runs: LiveRuns) {
    let Some(store) = ws.host_state() else {
        return;
    };
    let mut tick = state.tick;
    let window = ws.session.window.peek().0.clone();
    let mut open = BTreeMap::<u64, Open>::new();
    runs.keep_news(true);
    let mut seen = runs.version();
    loop {
        if open.is_empty() {
            seen = runs.changed(seen).await;
        }
        let now = now_ms();
        for (id, news) in runs.news() {
            if let News::Started(start) = &news {
                let random = uuid::Uuid::new_v4().as_u128() as u64;
                let run = RunId::new(now, random);
                // Which flow it came from the program does not say, and it is
                // not guessed (ADR-0037).
                let recorder = Recorder::new(run, start, &window, None, now);
                let session = ws.saved_sessions.active.peek().clone();
                open.insert(
                    id,
                    Open {
                        session,
                        recorder,
                        began: false,
                        failed: 0,
                    },
                );
            } else if let Some(run) = open.get_mut(&id) {
                match news {
                    News::Did(change) => run.recorder.take(&change, now),
                    _ => run.recorder.close(RunStatus::Lost, now),
                }
            }
        }
        for run in open.values_mut() {
            let Some(batch) = run.recorder.write(&run.session, now) else {
                continue;
            };
            let mut wrote = (store.write)(batch).await;
            let first = wrote.is_ok() && !std::mem::replace(&mut run.began, wrote.is_ok());
            if first {
                wrote = tidy(store, &run.session, KEEP, now).await;
            } else if wrote.is_err() {
                run.failed += 1;
                run.recorder.write_again(now);
            } else {
                run.failed = 0;
            }
            if let Err(error) = wrote {
                ws.set_status(t!(ws, L, "runs-not-written", error = error));
            }
            if first || run.is_done() {
                tick += 1;
            }
        }
        open.retain(|_, run| !run.is_done());
        futures_timer::Delay::new(LOOK).await;
    }
}
