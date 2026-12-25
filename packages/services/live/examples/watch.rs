//! Reads a run from standard input as Moonkale would and says what it got:
//! `julia chain.jl | cargo run -p moonkale-live --example watch`

use moonkale_live::{Change, Live, Recorder};
use moonkale_state::runs::{RunId, RunStatus, Runs};
use moonkale_state::{MemoryStore, StateStore};
use std::io::Read;
use std::time::Instant;

fn main() {
    let store = MemoryStore::default();
    let runs = Runs::new(&store, "watch");
    let (began, id) = (Instant::now(), RunId::new(0, 0));
    let now = || began.elapsed().as_millis() as u64;
    let (mut live, mut recorder) = (Live::new(), None::<Recorder>);
    let (mut input, mut buffer) = (std::io::stdin().lock(), vec![0; 64 * 1024]);
    let mut writes = 0;
    loop {
        let read = input.read(&mut buffer).expect("standard input");
        let changes = if read == 0 {
            live.close()
        } else {
            live.feed(&buffer[..read])
        };
        for change in &changes {
            if *change == Change::Started {
                let start = live.start().expect("it has started");
                recorder = Some(Recorder::new(id, start, "watch", None, now()));
            }
            if let Some(recorder) = &mut recorder {
                recorder.take(change, now());
            }
        }
        if let Some(recorder) = &mut recorder {
            if let Some(batch) = recorder.write("watch", now()) {
                store.write(batch).expect("the store");
                writes += 1;
            }
        }
        if read == 0 {
            break;
        }
    }
    let Some(mut recorder) = recorder else {
        println!("no run in this; refused: {:?}", live.refused());
        std::process::exit(1);
    };
    recorder.close(RunStatus::Lost, now());
    if let Some(batch) = recorder.write("watch", now()) {
        store.write(batch).expect("the store");
    }
    println!("{:#?}", runs.get(id).unwrap().unwrap());
    for (name, series) in runs.series(id).unwrap() {
        println!(
            "{name}: {:?} after {} buckets, first bad step {:?}",
            series.value(),
            series.buckets.len(),
            series.first_bad
        );
    }
    for (_, step) in runs.steps(id).unwrap() {
        println!("log ({:?}):\n{}", step.status, step.log);
    }
    println!(
        "steps {:?} to {:?}, {} values, {writes} writes while it ran, refused: {:?}",
        live.first_step(),
        live.last_step(),
        live.now().len(),
        live.refused()
    );
}
