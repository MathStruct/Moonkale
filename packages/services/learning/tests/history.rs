use moonkale_learning::dates::{day_of, due_after, states};
use moonkale_learning::events::{date_of, read, stamp, unite, write, Answer, Event, Moment};
use serde_json::Value;

fn day(at: &str) -> i64 {
    day_of(Moment::read(at).unwrap())
}

#[test]
fn the_shared_histories_give_the_dates_written_beside_them() {
    let file: Value = serde_json::from_str(include_str!("histories.json")).unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert!(cases.len() > 10);
    for case in cases {
        let events: Vec<Event> = serde_json::from_value(case["events"].clone()).unwrap();
        let states = states(&events, str::to_string);
        let expected = case["due"].as_object().unwrap();
        assert_eq!(states.len(), expected.len(), "{}", case["name"]);
        for (item, due) in expected {
            let state = &states[item];
            let found = state.due.map(|due| {
                let (y, m, d) = date_of(due);
                let open = if state.open > 0 { " open" } else { "" };
                format!("{y:04}-{m:02}-{d:02}{open}")
            });
            assert_eq!(found.as_deref(), due.as_str(), "{}: {item}", case["name"]);
        }
    }
}

#[test]
fn the_clock() {
    let utc = Moment::read("2026-12-23T15:04:11.123Z").unwrap().utc;
    assert_eq!(utc, 1_798_038_251_123);
    assert_eq!(stamp(utc, 60), "2026-12-23T16:04:11.123+01:00");
    assert_eq!(stamp(utc, -210), "2026-12-23T11:34:11.123-03:30");
    assert_eq!(stamp(utc, 0), "2026-12-23T15:04:11.123+00:00");
    for offset in [-720, -210, 0, 345, 840] {
        assert_eq!(Moment::read(&stamp(utc, offset)).unwrap().utc, utc);
    }
    // the day begins at 4
    assert_eq!(
        day("2026-01-02T03:59:59+01:00"),
        day("2026-01-01T04:00:00+01:00")
    );
    assert_eq!(date_of(day("2024-02-29T12:00:00Z")), (2024, 2, 29));
    for bad in [
        "now",
        "2026-13-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-01-01T00:00:00",
        "2026-01-01T00:00:00+1:00",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T0é:00:00Z",
        "2026-01-01T00:00:00Zé",
    ] {
        assert_eq!(Moment::read(bad), None, "{bad}");
    }
}

fn answer(id: &str, at: &str, answer: Answer) -> Event {
    Event::answered(id.into(), at.into(), "d".into(), "a", "h", answer, 0, 1)
}

#[test]
fn a_file_is_read_back_and_unknown_things_are_kept() {
    let mut first = answer("1", "2026-01-01T12:00:00Z", Answer::Good);
    first
        .more
        .insert("extra".into(), serde_json::json!({"deep": [1]}));
    let later = r#"{"id":"x","type":"later","at":"2026-01-01T00:00:00Z","device":"d","what":1}"#;
    let events = vec![first.clone(), serde_json::from_str(later).unwrap()];
    let text = write(&events);
    let file = read(&text).unwrap();
    assert_eq!((file.events, file.bad), (events, vec![]));

    let broken = format!("{text}\n[]\n{{\"id\":\"y\"\n{{\"id\":\"y\",\"type\":\"undo\",\"at\":\"2026-01-01T00:00:00Z\",\"device\":\"d\"}}\n");
    let file = read(&broken).unwrap();
    assert_eq!((file.events.len(), file.bad.len()), (2, 3));
    assert!(read("a,b\n1,2").is_err() && read("").is_err());
    assert!(read(r#"{"format":"mathstruct-events","version":2}"#)
        .unwrap_err()
        .contains('2'));

    // the one that is there stays (§6.5)
    let mut other = first.clone();
    other.more.insert("answer".into(), "easy".into());
    let new = answer("2", "2026-01-02T12:00:00Z", Answer::Hard);
    let united = unite(
        &[first.clone()],
        vec![first, other, new.clone(), new.clone()],
    );
    assert_eq!(
        (united.added, united.known, united.differing),
        (vec![new], 2, 1)
    );
}

#[test]
fn an_undo_counts_and_the_days_after_each_grade_are_those_that_follow() {
    let mut events = vec![
        answer("1", "2026-01-01T12:00:00Z", Answer::Good),
        answer("2", "2026-01-03T12:00:00Z", Answer::Easy),
    ];
    events.push(Event::undo(
        "3".into(),
        "2026-01-03T12:00:01Z".into(),
        "d".into(),
        "2",
    ));
    let at = "2026-01-03T12:00:02Z";
    let due = due_after(&events, "a", at, str::to_string);
    for (grade, due) in Answer::GRADES.into_iter().zip(due) {
        let mut then = events.clone();
        then.push(answer("4", at, grade));
        assert_eq!(states(&then, str::to_string)["a"].due, Some(due));
    }
    assert!(due.windows(2).all(|d| d[0] <= d[1]) && due[0] < due[3]);
}
