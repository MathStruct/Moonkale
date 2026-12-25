use moonkale_live::{LiveRuns, State, RUNS};
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

fn start(title: &str) -> String {
    format!("{{\"moonkale\":\"start\",\"v\":1,\"kind\":\"example\",\"title\":\"{title}\"}}\r\n")
}

fn step(n: u64, mean: f64) -> String {
    format!("{{\"moonkale\":\"step\",\"n\":{n},\"nodes\":{{\"x\":{{\"mean\":{mean}}}}}}}\r\n")
}

fn mean(runs: &LiveRuns, id: u64) -> f64 {
    runs.with(id, |live| live.now().nodes["x"]["mean"].0)
        .unwrap()
}

#[test]
fn a_run_is_found_between_what_a_terminal_shows() {
    let runs = LiveRuns::default();
    let mut tap = runs.tap();
    let output = format!(
        "$ julia model.jl\r\n\x1b[32mInfo\x1b[0m\r\n{}50% {}{}",
        start("chain"),
        step(1, 0.5),
        step(2, 0.75)
    );
    // Cut everywhere.
    for byte in output.as_bytes() {
        tap.feed(&[*byte]);
    }
    let list = runs.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "chain");
    assert_eq!(list[0].state, State::Running);
    assert_eq!(mean(&runs, list[0].id), 0.75);
    tap.feed(b"{\"moonkale\":\"end\",\"ok\":true}\r\n$ ");
    assert_eq!(runs.list()[0].state, State::Done);
    // A terminal that closes later changes nothing about it.
    drop(tap);
    assert_eq!(runs.list()[0].state, State::Done);
}

#[test]
fn runs_follow_each_other_and_one_without_an_end_is_lost() {
    let runs = LiveRuns::default();
    let mut tap = runs.tap();
    // Without a start there is no run, and a broken start ends none.
    tap.feed(step(1, 1.0).as_bytes());
    assert!(runs.list().is_empty());
    tap.feed(start("first").as_bytes());
    tap.feed(b"{\"moonkale\":\"start\",\"v\":99,\"kind\":\"new\"}\n");
    assert_eq!(runs.list()[0].state, State::Running);
    tap.feed((start("second") + &step(1, 2.0)).as_bytes());
    let list = runs.list();
    assert_eq!(
        (list[0].title.as_str(), &list[0].state),
        ("second", &State::Running)
    );
    assert_eq!(
        (list[1].title.as_str(), &list[1].state),
        ("first", &State::Lost)
    );
    drop(tap);
    assert_eq!(runs.list()[0].state, State::Lost);
}

#[test]
fn two_terminals_keep_their_runs_apart() {
    let runs = LiveRuns::default();
    let (mut one, mut two) = (runs.tap(), runs.tap());
    one.feed(start("one").as_bytes());
    two.feed(start("two").as_bytes());
    one.feed(step(1, 1.0).as_bytes());
    two.feed(step(1, 2.0).as_bytes());
    let list = runs.list();
    assert_eq!(mean(&runs, list[0].id), 2.0);
    assert_eq!(mean(&runs, list[1].id), 1.0);
}

#[test]
fn the_oldest_run_goes_and_one_still_running_stays_longest() {
    let runs = LiveRuns::default();
    let mut long = runs.tap();
    long.feed(start("long").as_bytes());
    let mut tap = runs.tap();
    for n in 0..RUNS + 2 {
        tap.feed(start(&n.to_string()).as_bytes());
        tap.feed(b"{\"moonkale\":\"end\",\"ok\":false,\"message\":\"no\"}\n");
    }
    let list = runs.list();
    assert_eq!(list.len(), RUNS);
    assert_eq!(list.last().unwrap().title, "long");
    assert_eq!(list[0].state, State::Failed("no".into()));
}

#[test]
fn whoever_waits_is_woken_by_a_change() {
    struct Count(AtomicUsize);
    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let runs = LiveRuns::default();
    let woken = Arc::new(Count(AtomicUsize::new(0)));
    let waker = Waker::from(woken.clone());
    let mut context = Context::from_waker(&waker);
    let seen = runs.version();
    let mut waiting = std::pin::pin!(runs.changed(seen));
    assert!(waiting.as_mut().poll(&mut context).is_pending());
    let mut tap = runs.tap();
    tap.feed(b"only text\n");
    assert_eq!(woken.0.load(Ordering::SeqCst), 0);
    tap.feed(start("chain").as_bytes());
    assert_eq!(woken.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        waiting.as_mut().poll(&mut context),
        Poll::Ready(runs.version())
    );
}
