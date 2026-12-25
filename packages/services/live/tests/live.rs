use moonkale_live::*;
use moonkale_state::runs::{RunId, RunStatus, Runs};
use moonkale_state::MemoryStore;

const START: &str = r#"{"moonkale":"start","v":1,"kind":"rxinfer","title":"chain","params":{"rate":0.1},"environment":{"julia":"1.13"},"seed":7}
"#;

fn started() -> Live {
    let mut live = Live::new();
    assert_eq!(live.feed(START.as_bytes()), [Change::Started]);
    live
}

fn mean(values: &Values, node: &str) -> f64 {
    values.nodes[node]["mean"].0
}

#[test]
fn a_run_arrives_however_it_is_cut() {
    let text = format!(
        "{START}hello from println\r\n{}\n{}\n{}",
        r#"{"moonkale":"step","n":1,"scalars":{"free_energy":2.5},"nodes":{"θ":{"mean":0.5,"var":1}},"edges":{"f>θ":{"mean":0.1}}}"#,
        r#"{"moonkale":"output","name":"posterior","kind":"table","path":"out.csv"}"#,
        r#"{"moonkale":"end","ok":true}"#
    );
    let whole = {
        let mut live = Live::new();
        let mut changes = live.feed(text.as_bytes());
        changes.extend(live.close());
        changes
    };
    assert_eq!(whole.len(), 5);
    assert_eq!(whole[1], Change::Log("hello from println".into()));
    assert!(matches!(&whole[4], Change::Ended(end) if end.ok));
    for size in [1, 2, 7, 64] {
        let mut live = Live::new();
        let mut changes = Vec::new();
        for part in text.as_bytes().chunks(size) {
            changes.extend(live.feed(part));
        }
        changes.extend(live.close());
        assert_eq!(changes, whole, "{size} bytes at a time");
        assert_eq!(mean(live.now(), "θ"), 0.5);
        assert_eq!(live.now().len(), 4);
        assert_eq!(live.refused(), (0, 0, None));
    }
}

#[test]
fn a_message_after_a_progress_bar_is_a_message() {
    let mut live = started();
    let changes = live.feed(b"\r 50%\r 51%{\"moonkale\":\"step\",\"n\":1}\n\n");
    assert_eq!(changes[0], Change::Log("\r 50%\r 51%".into()));
    assert!(matches!(changes[1], Change::Step(_)));
    assert_eq!(changes[2], Change::Log(String::new()));
}

#[test]
fn a_step_says_only_what_changed_and_any_recent_step_comes_back() {
    let mut live = started();
    for n in 0..WINDOW_STEPS as u64 + 100 {
        let y = if n == 3 { r#","y":{"mean":9}"# } else { "" };
        live.feed(
            format!(
                "{{\"moonkale\":\"step\",\"n\":{n},\"nodes\":{{\"x\":{{\"mean\":{n}}}{y}}}}}\n"
            )
            .as_bytes(),
        );
    }
    assert_eq!(live.first_step(), Some(100));
    assert_eq!(live.at(99), None);
    for n in [100, 101, 2500, live.last_step().unwrap()] {
        let then = live.at(n).unwrap();
        assert_eq!(mean(&then, "x"), n as f64);
        // it changed before the window and is still known in it
        assert_eq!(mean(&then, "y"), 9.0);
        assert_eq!(then.len(), 2);
    }
    assert_eq!(live.at(u64::MAX).as_ref(), Some(live.now()));
}

#[test]
fn what_cannot_be_used_is_counted_and_the_run_goes_on() {
    let mut live = Live::new();
    let lines = [
        r#"{"moonkale":"step","n":1}"#, // before the start
        r#"{"moonkale":"start","v":2,"kind":"later"}"#,
        START.trim(),
        START.trim(),                   // a second one
        r#"{"moonkale":"step","n":5}"#, // fine
        r#"{"moonkale":"step","n":4}"#, // backwards
        r#"{"moonkale":"step","n":"#,
        r#"{"moonkale":"dance"}"#,
        r#"{"moonkale":"step","n":6,"scalars":{"a":"many"}}"#,
        r#"{"moonkale":"step","n":6,"new":true}"#, // a field from later: fine
    ];
    let changes: Vec<_> = lines
        .iter()
        .flat_map(|line| live.feed(format!("{line}\n").as_bytes()))
        .collect();
    assert_eq!(changes.len(), 3, "{changes:?}");
    assert_eq!(live.refused().0, 7);
    assert_eq!(live.last_step(), Some(6));

    // a line without an end does not fill the memory, and the next one is read
    for _ in 0..40 {
        live.feed(&[b'x'; 100_000]);
    }
    let after = live.feed(b"\n{\"moonkale\":\"end\",\"ok\":false,\"message\":\"no\"}\n");
    assert!(matches!(&after[..], [Change::Ended(end)] if !end.ok && end.message == "no"));
    assert_eq!(live.refused().0, 8);
    assert!(live.feed(b"{\"moonkale\":\"step\",\"n\":9}\n").is_empty());
}

#[test]
fn names_and_their_number_are_limited() {
    let mut live = started();
    let long = "n".repeat(NAME_BYTES + 1);
    live.feed(
        format!("{{\"moonkale\":\"step\",\"n\":1,\"scalars\":{{\"{long}\":1,\"a\":1}},\"nodes\":{{\"{long}\":{{\"mean\":1}}}}}}\n")
            .as_bytes(),
    );
    assert_eq!((live.now().len(), live.refused().1), (1, 2));
    let mut n = 0;
    while n < KEYS + 5000 {
        let fields: Vec<_> = (n..n + 5000).map(|i| format!("\"v{i}\":1")).collect();
        live.feed(
            format!(
                "{{\"moonkale\":\"step\",\"n\":2,\"scalars\":{{{}}}}}\n",
                fields.join(",")
            )
            .as_bytes(),
        );
        n += 5000;
    }
    assert_eq!(live.now().len(), KEYS);
    assert_eq!(live.refused().1, 2 + 5001);
    // a known value still changes
    live.feed(b"{\"moonkale\":\"step\",\"n\":3,\"scalars\":{\"a\":7}}\n");
    assert_eq!(live.now().scalars["a"], Number(7.0));
}

fn feed(live: &mut Live, recorder: &mut Recorder, line: &str) {
    for change in live.feed(format!("{line}\n").as_bytes()) {
        recorder.take(&change);
    }
}

#[test]
fn the_record_is_written_once_a_second_and_ends_as_the_run_did() {
    let store = MemoryStore::default();
    let runs = Runs::new(&store, "default");
    let mut live = started();
    let id = RunId::new(1000, 1);
    let from = Some(("folder:x".to_string(), "chain.flow.json".to_string()));
    let mut rec = Recorder::new(id, live.start().unwrap(), "p1", from.clone(), 1000);
    let mut writes = 0;
    for n in 0..500u64 {
        // five seconds, a step every 10 ms
        let value = if n == 250 {
            "\"NaN\"".into()
        } else {
            n.to_string()
        };
        feed(&mut live, &mut rec, &format!("{{\"moonkale\":\"step\",\"n\":{n},\"scalars\":{{\"loss\":{value}}},\"nodes\":{{\"x\":{{\"mean\":{n}}}}}}}"));
        writes += rec.write(&runs, 1000 + n * 10).unwrap() as u32;
    }
    assert_eq!(writes, 5);
    let stored = runs.get(id).unwrap().unwrap();
    assert_eq!((&stored.status, &stored.from), (&RunStatus::Running, &from));
    assert_eq!((stored.seed, stored.title.as_str()), (Some(7), "chain"));

    feed(&mut live, &mut rec, "WARNING: slow");
    feed(
        &mut live,
        &mut rec,
        r#"{"moonkale":"output","name":"p","kind":"table","path":"p.csv"}"#,
    );
    feed(&mut live, &mut rec, r#"{"moonkale":"end","ok":true}"#);
    rec.finish(live.end(), RunStatus::Lost, &runs, 6000)
        .unwrap();
    let stored = runs.get(id).unwrap().unwrap();
    assert_eq!(
        (&stored.status, stored.ended_ms),
        (&RunStatus::Done, Some(6000))
    );
    assert_eq!(stored.outputs.len(), 1);
    assert_eq!(&stored, rec.run());
    let series = runs.series(id).unwrap();
    assert_eq!(series.keys().collect::<Vec<_>>(), ["loss", "x.mean"]);
    assert_eq!(series["loss"].first_bad, Some(250));
    assert_eq!(series["x.mean"].value(), Some(499.0));
    let steps = runs.steps(id).unwrap();
    assert_eq!(steps[0].1.log, "WARNING: slow\n");
    assert_eq!(steps[0].1.status, RunStatus::Done);
}

#[test]
fn a_run_that_stops_without_a_word_is_lost() {
    let store = MemoryStore::default();
    let runs = Runs::new(&store, "default");
    let live = started();
    let id = RunId::new(1, 1);
    let mut rec = Recorder::new(id, live.start().unwrap(), "p1", None, 1);
    rec.finish(live.end(), RunStatus::Lost, &runs, 2).unwrap();
    assert_eq!(runs.get(id).unwrap().unwrap().status, RunStatus::Lost);
}

#[test]
fn many_nodes_leave_room_for_the_runs_own_numbers() {
    let mut live = started();
    let mut rec = Recorder::new(RunId::new(1, 1), live.start().unwrap(), "p1", None, 1);
    let nodes: Vec<_> = (0..5000)
        .map(|i| format!("\"x{i}\":{{\"mean\":1}}"))
        .collect();
    feed(
        &mut live,
        &mut rec,
        &format!(
            "{{\"moonkale\":\"step\",\"n\":1,\"nodes\":{{{}}}}}",
            nodes.join(",")
        ),
    );
    assert_eq!((rec.series().len(), rec.left_out()), (SERIES / 2, 1000));
    feed(
        &mut live,
        &mut rec,
        r#"{"moonkale":"step","n":1,"scalars":{"loss":1}}"#,
    );
    assert!(rec.series().contains_key("loss"));
}
