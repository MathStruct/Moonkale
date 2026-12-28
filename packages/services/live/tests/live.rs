use moonkale_live::*;
use moonkale_state::runs::{RunId, RunStatus, Runs};
use moonkale_state::{MemoryStore, StateStore};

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

fn feed(live: &mut Live, recorder: &mut Recorder, line: &str, now_ms: u64) {
    for change in live.feed(format!("{line}\n").as_bytes()) {
        recorder.take(&change, now_ms);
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
        let now = 1000 + n * 10;
        feed(&mut live, &mut rec, &format!("{{\"moonkale\":\"step\",\"n\":{n},\"scalars\":{{\"loss\":{value}}},\"nodes\":{{\"x\":{{\"mean\":{n}}}}}}}"), now);
        if let Some(batch) = rec.write("default", now) {
            store.write(batch).unwrap();
            writes += 1;
        }
    }
    assert_eq!(writes, 5);
    let stored = runs.get(id).unwrap().unwrap();
    assert_eq!((&stored.status, &stored.from), (&RunStatus::Running, &from));
    assert_eq!((stored.seed, stored.title.as_str()), (Some(7), "chain"));

    feed(&mut live, &mut rec, "WARNING: slow", 5990);
    let output = r#"{"moonkale":"output","name":"p","kind":"table","path":"p.csv"}"#;
    feed(&mut live, &mut rec, output, 5990);
    feed(&mut live, &mut rec, r#"{"moonkale":"end","ok":true}"#, 5995);
    // what the terminal says afterwards does not change how it ended
    rec.close(RunStatus::Lost, 6000);
    assert!(rec.is_over() && !rec.is_written());
    store.write(rec.write("default", 6000).unwrap()).unwrap();
    assert!(rec.is_written());
    assert_eq!(rec.write("default", 99_999_999), None);
    let stored = runs.get(id).unwrap().unwrap();
    assert_eq!(
        (&stored.status, stored.ended_ms),
        (&RunStatus::Done, Some(5995))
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
fn a_run_without_news_says_that_it_is_there() {
    let live = started();
    let mut rec = Recorder::new(RunId::new(1, 1), live.start().unwrap(), "p1", None, 1);
    assert!(rec.write("s", 1).is_some());
    assert_eq!(rec.write("s", 20_000), None);
    assert_eq!(rec.write("s", 30_001).unwrap().ops.len(), 1);
    assert_eq!(rec.run().seen_ms, Some(30_001));
}

#[test]
fn what_did_not_arrive_is_written_again_and_much_is_written_seldom() {
    let mut live = started();
    let mut rec = Recorder::new(RunId::new(1, 1), live.start().unwrap(), "p1", None, 1);
    let step = |n: u64| {
        let values: Vec<_> = (0..60).map(|i| format!("\"v{i}\":{n}.5")).collect();
        let values = values.join(",");
        format!("{{\"moonkale\":\"step\",\"n\":{n},\"scalars\":{{{values}}}}}")
    };
    for n in 0..1000 {
        feed(&mut live, &mut rec, &step(n), 1);
    }
    let first = rec.write("s", 1).unwrap();
    assert_eq!(first.ops.len(), 61);
    // several megabytes: not a second later
    feed(&mut live, &mut rec, &step(1000), 2);
    assert_eq!(rec.write("s", 5000), None);
    assert!(rec.write("s", 60_000).is_some());
    rec.write_again(60_000);
    assert_eq!(rec.write("s", 61_000), None);
    assert_eq!(rec.write("s", 65_000).unwrap().ops.len(), 61);
}

#[test]
fn whoever_keeps_records_hears_what_every_run_did() {
    let runs = LiveRuns::default();
    let start = |name: &str| format!("{{\"moonkale\":\"start\",\"v\":1,\"kind\":\"{name}\"}}\n");
    let step = b"{\"moonkale\":\"step\",\"n\":1,\"scalars\":{\"a\":1}}\n";
    // nobody asked: nothing is kept
    let mut early = runs.tap();
    early.feed(start("early").as_bytes());
    assert!(runs.news().is_empty());
    runs.keep_news(true);
    let mut tap = runs.tap();
    tap.feed(start("a").as_bytes());
    tap.feed(step);
    tap.feed(start("b").as_bytes());
    let kinds = |news: Vec<(u64, News)>| -> Vec<String> {
        let name = |(id, news): (u64, News)| match news {
            News::Started(start) => format!("{id} {}", start.kind),
            News::Did(change) => format!("{id} {}", matches!(change, Change::Step(_))),
            News::Lost => format!("{id} lost"),
        };
        news.into_iter().map(name).collect()
    };
    assert_eq!(kinds(runs.news()), ["2 a", "2 true", "2 lost", "3 b"]);
    // more than are kept: one that is over goes, then the oldest
    let mut more: Vec<_> = (0..4).map(|_| runs.tap()).collect();
    for tap in &mut more[..3] {
        tap.feed(start("c").as_bytes());
    }
    assert_eq!(kinds(runs.news()), ["4 c", "5 c", "1 lost", "6 c"]);
    drop(tap);
    assert_eq!(kinds(runs.news()), ["3 lost"]);
    runs.keep_news(false);
    more[3].feed(start("d").as_bytes());
    assert!(runs.news().is_empty());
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
        1,
    );
    assert_eq!((rec.series().len(), rec.left_out()), (SERIES / 2, 1000));
    feed(
        &mut live,
        &mut rec,
        r#"{"moonkale":"step","n":1,"scalars":{"loss":1}}"#,
        1,
    );
    assert!(rec.series().contains_key("loss"));
}

/// What a program of Moonkale's RxInfer generator printed, run with RxInfer
/// 6.4.0: μ measured by two instances of a subsystem, each with its own
/// precision `tau`, 30 mean-field iterations.
#[test]
fn a_recorded_rxinfer_run_is_read_iteration_by_iteration() {
    let text = include_bytes!("fixtures/rxinfer-noisy.out");
    let mut live = Live::new();
    let mut changes = live.feed(text);
    changes.extend(live.close());
    assert_eq!(live.refused(), (0, 0, None));
    assert_eq!(live.start().unwrap().kind, "rxinfer");
    assert!(live.end().unwrap().ok);
    let steps = changes.iter().filter(|c| matches!(c, Change::Step(_)));
    assert_eq!(steps.count(), 30);
    assert_eq!((live.first_step(), live.last_step()), (Some(1), Some(30)));
    // The posteriors it printed are the last step's, on the flow's block
    // ids; those inside a subsystem instance under their path.
    for (block, printed) in [
        ("mu", "μ"),
        ("n-a/tau", "noisy_1_τ"),
        ("n-b/tau", "noisy_2_τ"),
    ] {
        let prefix = format!("mean({printed}) = ");
        let line = changes.iter().find_map(|c| match c {
            Change::Log(line) => line.strip_prefix(&prefix),
            _ => None,
        });
        let want: f64 = line.expect("printed").parse().unwrap();
        assert_eq!(mean(live.now(), block), want, "{block}");
    }
    // Gone back to, an iteration shows what it showed then: beliefs move
    // and the free energy falls.
    let (first, last) = (live.at(1).unwrap(), live.at(30).unwrap());
    assert!(mean(&first, "mu") < 0.001 && mean(&last, "mu") > 1.0);
    assert!(first.scalars["free_energy"].0 > last.scalars["free_energy"].0);
}

/// What a program of Moonkale's Lenticulum generator printed, run with
/// Lenticulum at `e5881a5`: x0 ~ N(1, 2), x1 = 2 x0 + 1 ± 0.1 and
/// y = -0.5 x1 + 3 ± 0.5 with y = 1.2, the prior's wire one-way (`p`, `x0`,
/// `m`, `x1`, `s`, `y` are the block ids). The expected values are worked out
/// from those numbers alone, not taken from Lenticulum.
#[test]
fn a_recorded_lenticulum_run_has_its_messages_and_energies() {
    let text = include_bytes!("fixtures/lenticulum-chain.out");
    let mut live = Live::new();
    live.feed(text);
    live.close();
    assert_eq!(live.refused(), (0, 0, None));
    assert_eq!(live.start().unwrap().kind, "lenticulum");
    assert!(live.end().unwrap().ok);
    let now = live.now();
    let close = |a: f64, b: f64, what: &str| assert!((a - b).abs() < 1e-9, "{what}: {a}, not {b}");
    // Every message of the chain, sender>receiver. The prior's wire sends
    // only to x0, so there is no `x0>p`.
    let messages = [
        ("p>x0", 1.0, 2.0),
        ("x0>m", 1.0, 2.0),
        ("m>x1", 3.0, 8.1),
        ("x1>s", 3.0, 8.1),
        ("y>s", 1.2, 0.0),
        ("s>x1", 3.6, 2.0),
        ("x1>m", 3.6, 2.0),
        ("m>x0", 1.3, 0.525),
        ("s>y", 1.5, 2.525),
    ];
    assert_eq!(now.edges.keys().map(String::as_str).collect::<Vec<_>>(), {
        let mut keys: Vec<_> = messages.iter().map(|(key, ..)| *key).collect();
        keys.sort_unstable();
        keys
    });
    for (key, mean, var) in messages {
        close(now.edges[key]["mean"].0, mean, key);
        close(now.edges[key]["var"].0, var, key);
    }
    // The Bethe factor energies, E[-ln f] minus the entropy of the factor's
    // belief. The one-way prior has none.
    close(now.nodes["m"]["energy"].0, -0.960_592_043_601_622_4, "m");
    close(now.nodes["s"]["energy"].0, -0.678_292_334_687_769_2, "s");
    assert!(!now.nodes.contains_key("p"));
    // Gone back to, a sweep shows what had arrived by then.
    let second = live.at(2).unwrap();
    assert!(second.edges.contains_key("x0>m") && !second.edges.contains_key("m>x1"));
}
