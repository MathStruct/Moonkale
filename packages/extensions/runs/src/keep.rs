//! The records in the store of the folder's host, which answers later: the
//! rules are `moonkale_state::runs`.

use moonkale_ext_api::StateAccess;
use moonkale_state::runs::{
    end, heads, run_key, series, session_key, steps, surplus, Run, RunId, RunStatus, Series, Step,
    PARTS,
};
use moonkale_state::tables::{RUNS, RUN_SERIES, RUN_STEPS};
use moonkale_state::{put_in, Batch, Entries, Key};
use std::collections::BTreeMap;

/// The newest runs of a session that stay; a pinned one always does.
pub const KEEP: usize = 100;

async fn scan(store: StateAccess, table: &str, under: &Key) -> Result<Entries, String> {
    (store.scan)(table.to_string(), under.as_bytes().to_vec()).await
}

pub async fn list(store: StateAccess, session: &str) -> Result<Vec<Run>, String> {
    Ok(heads(&scan(store, RUNS, &session_key(session)).await?))
}

/// A run's steps and series.
pub type Parts = (Vec<(u64, Step)>, BTreeMap<String, Series>);

pub async fn parts(store: StateAccess, session: &str, id: RunId) -> Result<Parts, String> {
    let key = run_key(session, id);
    let said = steps(&key, &scan(store, RUN_STEPS, &key).await?);
    Ok((said, series(&key, &scan(store, RUN_SERIES, &key).await?)))
}

/// Deletes a run with its parts, never the files it names.
pub async fn delete(store: StateAccess, session: &str, id: RunId) -> Result<(), String> {
    let run = run_key(session, id);
    let mut batch = Batch::new().delete(RUNS, run.as_bytes());
    for table in PARTS {
        for (key, _) in scan(store, table, &run).await? {
            batch = batch.delete(table, key);
        }
    }
    (store.write)(batch).await
}

/// Only for a run that is over: an open one's head is its writer's.
pub async fn pin(store: StateAccess, session: &str, id: RunId, pinned: bool) -> Result<(), String> {
    let key = run_key(session, id);
    let found = (store.get)(RUNS.to_string(), key.as_bytes().to_vec()).await?;
    let mut run: Run =
        moonkale_state::decode(&found.ok_or("no such run")?).map_err(|error| error.to_string())?;
    run.pinned = pinned;
    (store.write)(put_in(Batch::new(), &key, &run)).await
}

/// Ends as lost what nobody writes any more, then deletes the runs beyond
/// `keep`.
pub async fn tidy(
    store: StateAccess,
    session: &str,
    keep: usize,
    now_ms: u64,
) -> Result<(), String> {
    let mut runs = list(store, session).await?;
    for run in runs.iter_mut().filter(|run| run.is_silent(now_ms)) {
        let key = run_key(session, run.id);
        let open = steps(&key, &scan(store, RUN_STEPS, &key).await?);
        let seen = run.seen_ms.unwrap_or(run.id.started_ms());
        (store.write)(end(session, run, open, RunStatus::Lost, seen)).await?;
    }
    for id in surplus(&runs, keep) {
        delete(store, session, id).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_executor::block_on;
    use moonkale_state::runs::SILENT_MS;
    use moonkale_state::MemoryStore;

    #[test]
    fn old_runs_go_the_pinned_stay_and_silent_ones_are_lost() {
        let store = moonkale_ext_api::local_state(std::sync::Arc::new(MemoryStore::new()));
        let id = |ms: u64| RunId::new(ms, 1);
        let mut batch = Batch::new();
        for ms in 1..=5 {
            let mut run = Run::new(id(ms), "rxinfer", "chain", "w");
            if ms != 4 {
                run.status = RunStatus::Done;
            }
            let key = run_key("s", run.id);
            batch = put_in(batch, &key, &run);
            batch = put_in(batch, &key.clone().u64(0), &Step::new("", ms));
            batch = put_in(batch, &key.str("loss"), &Series::default());
        }
        let runs = || block_on(list(store, "s")).unwrap();
        block_on(async {
            (store.write)(batch).await.unwrap();
            pin(store, "s", id(2), true).await.unwrap();
            tidy(store, "s", 1, 10).await.unwrap();
        });
        // the newest, the one that still runs, and the pinned one
        let ids: Vec<_> = runs().iter().map(|run| run.id).collect();
        assert_eq!(ids, [id(5), id(4), id(2)]);
        for table in PARTS {
            let left = block_on(scan(store, table, &session_key("s"))).unwrap();
            assert_eq!(left.len(), 3, "{table}");
        }

        block_on(tidy(store, "s", 5, 5 + SILENT_MS)).unwrap();
        let lost = &runs()[1];
        assert_eq!((&lost.status, lost.ended_ms), (&RunStatus::Lost, Some(4)));
        let (said, values) = block_on(parts(store, "s", id(4))).unwrap();
        assert_eq!(said[0].1.status, RunStatus::Lost);
        assert_eq!(values.len(), 1);

        block_on(delete(store, "s", id(4))).unwrap();
        assert_eq!(runs().len(), 2);
        assert_eq!(
            block_on(parts(store, "s", id(4))).unwrap(),
            Parts::default()
        );
        assert!(block_on(pin(store, "s", id(4), true)).is_err());
    }
}
