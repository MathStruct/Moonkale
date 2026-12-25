//! A running model on its flow (WP-38, LT-10, LT-12): the bar that names the
//! run and goes back over its steps, and the values at the blocks. The runs
//! come from the terminals (`moonkale_live::LiveRuns`). Nothing here changes
//! the document.

use crate::L;
use dioxus::prelude::*;
use moonkale_ext_api::flow::{Block, Flow, FlowLibrary, Role};
use moonkale_ext_api::{t, Workspace};
use moonkale_live::{Live, LiveRuns, Number, Seen, State, Values};
use std::collections::BTreeMap;
use std::time::Duration;

/// The least time between two drawings of a run.
const EVERY: Duration = Duration::from_millis(100);
/// How many of the run's own numbers the bar shows.
const SCALARS: usize = 3;

/// Which run a panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The newest one that has values for this flow's blocks.
    #[default]
    Newest,
    Nothing,
    Run(u64),
}

/// What a panel shows of the runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RunView {
    choice: Choice,
    /// The step gone back to; `None` follows the run.
    at: Option<u64>,
}

/// The runs, and a signal that moves when one of them did, ten times a second
/// at most.
pub(crate) fn use_runs(ws: Workspace) -> Signal<u64> {
    let runs = use_hook(|| live_runs(ws));
    let mut version = use_signal(|| 0);
    moonkale_ext_api::crash::use_future(move || {
        let runs = runs.clone();
        async move {
            loop {
                let seen = *version.peek();
                let next = runs.changed(seen).await;
                version.set(next);
                futures_timer::Delay::new(EVERY).await;
            }
        }
    });
    version
}

fn live_runs(ws: Workspace) -> LiveRuns {
    ws.shared_state(LiveRuns::default)
}

/// Does the run have a value for a block of this flow?
fn fits(flow: &Flow, live: &Live) -> bool {
    let nodes = &live.now().nodes;
    flow.blocks.iter().any(|b| nodes.contains_key(&b.id))
}

/// The runs of this flow, newest first, and the one chosen.
fn choose(runs: &LiveRuns, flow: &Flow, choice: Choice) -> (Vec<Seen>, Option<Seen>) {
    let mut list = runs.list();
    list.retain(|run| runs.with(run.id, |live| fits(flow, live)) == Some(true));
    let chosen = match choice {
        Choice::Nothing => None,
        // A run that is gone gives way to the newest.
        Choice::Run(id) => list.iter().find(|r| r.id == id).or(list.first()),
        Choice::Newest => list.first(),
    };
    let chosen = chosen.cloned();
    (list, chosen)
}

/// The step shown: the one gone back to, as far as it is still kept.
fn step_shown(live: &Live, at: Option<u64>) -> Option<u64> {
    let (first, last) = (live.first_step()?, live.last_step()?);
    Some(at.map_or(last, |n| n.clamp(first, last)))
}

/// Reads the values at the step shown, without a copy of the newest ones.
fn values_at<R>(live: &Live, at: Option<u64>, read: impl FnOnce(&Values) -> R) -> R {
    match step_shown(live, at).filter(|n| Some(*n) != live.last_step()) {
        Some(n) => read(&live.at(n).unwrap_or_default()),
        None => read(live.now()),
    }
}

/// A number in few characters: about four digits that say something.
fn short(number: Number) -> String {
    let n = number.0;
    if n.is_nan() {
        return "NaN".into();
    }
    if n == 0.0 {
        return "0".into();
    }
    let digits = n.abs().log10().floor();
    if !(-4.0..6.0).contains(&digits) {
        return format!("{n:.2e}");
    }
    format!("{n:.*}", (3.0 - digits).clamp(0.0, 6.0) as usize)
}

/// A block's values in one line: a belief as its mean and its standard
/// deviation, else the first two numbers by their names.
fn describe(fields: &BTreeMap<String, Number>) -> String {
    if let (Some(mean), Some(var)) = (fields.get("mean"), fields.get("var")) {
        return format!("{} ± {}", short(*mean), short(Number(var.0.sqrt())));
    }
    let mut out: Vec<String> = fields
        .iter()
        .take(2)
        .map(|(name, value)| format!("{name} {}", short(*value)))
        .collect();
    if fields.len() > 2 {
        out.push("…".into());
    }
    out.join("  ")
}

/// From a block's centre to its top edge, as the scene draws it.
fn above(flow: &Flow, block: &Block, libs: &[FlowLibrary]) -> f64 {
    let ports = flow.ports_of(libs, block);
    let symbol = ports.as_ref().and_then(|p| p.symbol);
    match (symbol, ports.as_ref().and_then(|p| p.role)) {
        (Some(s), _) if block.turn % 2 == 1 => s.width as f64 / 2.0,
        (Some(s), _) => s.height as f64 / 2.0,
        (None, Some(Role::Variable)) => 14.0,
        _ => 24.0,
    }
}

/// The bar under the toolbar, once a run has values for this flow.
#[component]
pub(crate) fn RunBar(
    ws: Workspace,
    flow: Signal<Flow>,
    version: Signal<u64>,
    view: Signal<RunView>,
) -> Element {
    let mut view = view;
    let _ = version();
    let runs = live_runs(ws);
    let RunView { choice, at } = view();
    let (list, chosen) = choose(&runs, &flow.read(), choice);
    if list.is_empty() {
        return rsx! {};
    }
    let shown = chosen.as_ref().and_then(|run| {
        runs.with(run.id, |live| {
            let step = step_shown(live, at)?;
            let scalars = values_at(live, at, |values| {
                let first = values.scalars.iter().take(SCALARS);
                first
                    .map(|(name, value)| format!("{name} {}", short(*value)))
                    .collect::<Vec<_>>()
            });
            Some((live.first_step()?, live.last_step()?, step, scalars))
        })?
    });
    let state = |state: &State| match state {
        State::Running => t!(ws, L, "flow-run-running"),
        State::Done => t!(ws, L, "flow-run-done"),
        State::Failed(message) => t!(ws, L, "flow-run-failed", error = message.clone()),
        State::Lost => t!(ws, L, "flow-run-lost"),
    };
    let kind = match chosen.as_ref().map(|run| &run.state) {
        Some(State::Running) => "running",
        Some(State::Done) => "done",
        Some(State::Failed(_)) => "failed",
        Some(State::Lost) => "lost",
        None => "none",
    };
    let step_now = shown.as_ref().map(|s| s.2.to_string());
    rsx! {
        div { class: "mk-flow-run", "data-state": kind, "data-step": step_now,
            // A key pressed here is the slider's or the list's, not the canvas's.
            onkeydown: moonkale_ext_api::crash::event(move |e: KeyboardEvent| {
                if !moonkale_ext_api::keys::primary(&e.modifiers()) { e.stop_propagation(); }
            }),
            select { class: "mk-flow-run-list", title: t!(ws, L, "flow-run-title"), "aria-label": t!(ws, L, "flow-run"),
                onchange: moonkale_ext_api::crash::event(move |e: FormEvent| {
                    let choice = e.value().parse().map_or(Choice::Nothing, Choice::Run);
                    view.set(RunView { choice, at: None });
                }),
                option { value: "", selected: chosen.is_none(), {t!(ws, L, "flow-run-none")} }
                for run in list.iter() {
                    option { key: "{run.id}", value: "{run.id}", selected: chosen.as_ref().is_some_and(|c| c.id == run.id), "{run.title} #{run.id}" }
                }
            }
            if let (Some(run), Some((first, last, step, scalars))) = (chosen.as_ref(), shown) {
                span { class: "mk-flow-run-state", {state(&run.state)} }
                input { r#type: "range", class: "mk-flow-run-step", min: "{first}", max: "{last}", step: "1", value: "{step}",
                    title: t!(ws, L, "flow-run-step-title"), "aria-label": t!(ws, L, "flow-run-step-title"),
                    disabled: first == last,
                    oninput: moonkale_ext_api::crash::event(move |e: FormEvent| {
                        if let Ok(n) = e.value().parse::<u64>() {
                            // The end of the slider is the run itself again.
                            view.with_mut(|v| v.at = (n < last).then_some(n));
                        }
                    }),
                }
                span { class: "mk-flow-run-at", {t!(ws, L, "flow-run-step", step = step.to_string(), last = last.to_string())} }
                if at.is_some() {
                    button { class: "mk-btn mk-flow-run-follow", title: t!(ws, L, "flow-run-follow-title"),
                        onclick: moonkale_ext_api::crash::event(move |_| view.with_mut(|v| v.at = None)),
                        {t!(ws, L, "flow-run-follow")}
                    }
                }
                for text in scalars { span { key: "{text}", class: "mk-flow-run-scalar", "{text}" } }
            }
        }
    }
}

/// The values, above their blocks; for the canvas layer, in its coordinates.
/// Only the outer flow: a run names blocks by their ids there.
#[component]
pub(crate) fn RunValues(
    ws: Workspace,
    flow: Signal<Flow>,
    version: Signal<u64>,
    view: Signal<RunView>,
) -> Element {
    let _ = version();
    let runs = live_runs(ws);
    let RunView { choice, at } = view();
    let flow = flow.read();
    let (_, Some(run)) = choose(&runs, &flow, choice) else {
        return rsx! {};
    };
    let libs = ws.contrib.flow_libraries.read();
    let labels = runs.with(run.id, |live| {
        values_at(live, at, |values| {
            let blocks = flow.blocks.iter().filter_map(|b| {
                let fields = values.nodes.get(&b.id)?;
                let y = b.y - above(&flow, b, &libs) - 4.0;
                Some((b.id.clone(), b.x, y, describe(fields)))
            });
            blocks.collect::<Vec<_>>()
        })
    });
    rsx! {
        for (id, x, y, text) in labels.unwrap_or_default() {
            div { key: "{id}", class: "mk-flow-run-value", "data-block": "{id}", style: "left:{x}px;top:{y}px;", "{text}" }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(ids: &[&str]) -> Flow {
        let blocks = ids.iter().map(|id| Block {
            id: (*id).into(),
            ..Default::default()
        });
        Flow {
            blocks: blocks.collect(),
            ..Default::default()
        }
    }

    fn run(runs: &LiveRuns, block: &str) -> u64 {
        let mut tap = runs.tap();
        tap.feed(b"{\"moonkale\":\"start\",\"v\":1,\"kind\":\"example\"}\n");
        for n in 1..=3 {
            let step = format!(
                "{{\"moonkale\":\"step\",\"n\":{n},\"nodes\":{{\"{block}\":{{\"mean\":{n}}}}}}}\n"
            );
            tap.feed(step.as_bytes());
        }
        runs.list()[0].id
    }

    #[test]
    fn a_flow_shows_the_newest_run_that_knows_its_blocks() {
        let runs = LiveRuns::default();
        let flow = flow(&["x", "y"]);
        let first = run(&runs, "x");
        let second = run(&runs, "y");
        run(&runs, "elsewhere");
        let chosen = |choice| choose(&runs, &flow, choice).1.map(|r| r.id);
        assert_eq!(choose(&runs, &flow, Choice::Newest).0.len(), 2);
        assert_eq!(chosen(Choice::Newest), Some(second));
        assert_eq!(chosen(Choice::Run(first)), Some(first));
        assert_eq!(chosen(Choice::Run(99)), Some(second));
        assert_eq!(chosen(Choice::Nothing), None);
    }

    #[test]
    fn a_step_gone_back_to_shows_its_values() {
        let runs = LiveRuns::default();
        let id = run(&runs, "x");
        let mean = |at| {
            runs.with(id, |live| {
                (
                    step_shown(live, at),
                    values_at(live, at, |v| v.nodes["x"]["mean"].0),
                )
            })
        };
        assert_eq!(mean(None), Some((Some(3), 3.0)));
        assert_eq!(mean(Some(2)), Some((Some(2), 2.0)));
        // Steps no longer kept: the oldest one that is.
        assert_eq!(mean(Some(0)), Some((Some(1), 1.0)));
        assert_eq!(mean(Some(9)), Some((Some(3), 3.0)));
    }

    #[test]
    fn numbers_and_beliefs_are_short() {
        for (n, text) in [
            (0.0, "0"),
            (1.0, "1.000"),
            (-12.3456, "-12.35"),
            (123456.7, "123457"),
            (0.012345, "0.01235"),
            (1.5e-9, "1.50e-9"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(short(Number(n)), text);
        }
        let fields = |f: &[(&str, f64)]| {
            let numbers = f.iter().map(|(name, n)| (name.to_string(), Number(*n)));
            describe(&numbers.collect())
        };
        assert_eq!(fields(&[("mean", 1.5), ("var", 4.0)]), "1.500 ± 2.000");
        assert_eq!(fields(&[("energy", 3.25)]), "energy 3.250");
        assert_eq!(
            fields(&[("a", 1.0), ("b", 2.0), ("c", 3.0)]),
            "a 1.000  b 2.000  …"
        );
    }
}
