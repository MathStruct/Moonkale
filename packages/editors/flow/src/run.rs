//! A run on its flow (WP-38, LT-10, LT-12, LT-13): the bar that names the run
//! and goes back over its steps, and the values at the blocks, of one run or
//! of two side by side. The runs come from `moonkale_live::LiveRuns`: the ones
//! found in the terminals, and the recorded ones the Runs panel puts there.
//! Nothing here changes the document.

use crate::messages::{arrow, drawn, Asked, Drawn, Messages, Wiring};
use crate::start::Launches;
use crate::L;
use dioxus::prelude::*;
use moonkale_core::NodeId;
use moonkale_ext_api::flow::{Block, Flow, FlowLibrary, Role, Wire};
use moonkale_ext_api::{t, Workspace};
use moonkale_live::{head, Live, LiveRuns, Number, Past, RunKey, Slot, State, Values};
use moonkale_state::runs::{differences, Difference, Output, Run, RunStatus};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

/// The least time between two drawings of a run.
const EVERY: Duration = Duration::from_millis(100);
/// How many of the run's own numbers the bar shows.
const SCALARS: usize = 3;
/// How many differences between two runs the bar names.
const DIFFERENCES: usize = 4;
/// How many of a run's files the bar offers.
const OUTPUTS: usize = 6;

/// A run a panel can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// Seen in a terminal.
    Live(u64),
    /// A recorded one.
    Past(Slot),
}

impl Pick {
    /// The value of its option in a list.
    fn value(self) -> String {
        match self {
            Pick::Live(id) => id.to_string(),
            Pick::Past(Slot::Shown) => "shown".into(),
            Pick::Past(Slot::Compared) => "compared".into(),
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "shown" => Some(Pick::Past(Slot::Shown)),
            "compared" => Some(Pick::Past(Slot::Compared)),
            id => id.parse().ok().map(Pick::Live),
        }
    }
}

/// Which run a panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Choice {
    /// The record the Runs panel put there, else the newest run that has
    /// values for this flow's blocks.
    #[default]
    Newest,
    Nothing,
    Run(Pick),
}

/// What a panel shows of the runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RunView {
    choice: Choice,
    /// The run compared with.
    against: Option<Pick>,
    /// When the records were put that were there when the choice was made: a
    /// later one is shown, whatever was chosen.
    seen: [u64; 2],
    /// The terminal this panel started a program in (WP-10): the first run
    /// found there is the flow's, whatever it sends.
    own: Option<u64>,
    /// Every wire with a message has its label, not only the selected ones.
    messages: bool,
}

/// Where a run's values are.
#[derive(Clone)]
enum Data {
    Live(u64),
    Past(Rc<Past>),
}

/// A run of this flow.
#[derive(Clone)]
struct Source {
    pick: Pick,
    name: String,
    state: State,
    data: Data,
}

impl Source {
    /// The key of the run's cursor, shared with its plot.
    fn key(&self) -> RunKey {
        match &self.data {
            Data::Live(id) => RunKey::Live(*id),
            Data::Past(past) => RunKey::Past(past.run.id),
        }
    }

    fn steps(&self, runs: &LiveRuns) -> Option<(u64, u64)> {
        match &self.data {
            Data::Live(id) => {
                runs.with(*id, |live| Some((live.first_step()?, live.last_step()?)))?
            }
            Data::Past(past) => past.steps(),
        }
    }

    /// Reads the values at step `n`, as near as the run has it.
    fn values<R>(
        &self,
        runs: &LiveRuns,
        flow: &Flow,
        at: Option<u64>,
        read: impl FnOnce(&Values) -> R,
    ) -> Option<R> {
        match &self.data {
            Data::Live(id) => runs.with(*id, |live| values_at(live, at, read)),
            Data::Past(past) => {
                let (first, last) = past.steps()?;
                let n = at.map_or(last, |n| n.clamp(first, last));
                Some(read(&past.values_at(n, |id| is_block(flow, id))))
            }
        }
    }

    /// The files it wrote.
    fn outputs(&self, runs: &LiveRuns) -> Vec<Output> {
        match &self.data {
            Data::Live(id) => runs
                .with(*id, |live| live.outputs().to_vec())
                .unwrap_or_default(),
            Data::Past(past) => past.run.outputs.clone(),
        }
    }

    /// What it was started with.
    fn head(&self, runs: &LiveRuns) -> Option<Run> {
        match &self.data {
            Data::Live(id) => runs.with(*id, |live| live.start().map(head))?,
            Data::Past(past) => Some(past.run.clone()),
        }
    }
}

/// What a panel has of the runs.
struct Chosen {
    all: Vec<Source>,
    main: Option<Source>,
    against: Option<Source>,
    /// A program was started here and has not sent anything yet.
    waiting: bool,
}

/// The state a record says.
fn recorded_state(status: &RunStatus) -> State {
    match status {
        RunStatus::Running => State::Running,
        RunStatus::Done => State::Done,
        RunStatus::Failed { message } => State::Failed(message.clone()),
        RunStatus::Cancelled | RunStatus::Lost => State::Lost,
    }
}

/// The view with the terminal this flow's last start opened.
fn viewed(ws: Workspace, flow: NodeId, view: RunView) -> RunView {
    RunView {
        own: Launches::of(ws).terminal(flow),
        ..view
    }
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

/// Whether a run's node id names a block of this flow: the block's id, or for
/// a block inside subsystems the ids of the subsystem blocks from the flow down
/// and its own, joined by `/` (ADR-0035). Block ids, not subflow ids: two
/// blocks may render the same subflow, and each has its own values.
fn is_block(flow: &Flow, id: &str) -> bool {
    if flow.blocks.iter().any(|b| b.id == id) {
        return true;
    }
    let Some((outer, own)) = id.rsplit_once('/') else {
        return false;
    };
    let outer: Vec<&str> = outer.split('/').collect();
    scope_blocks(flow, &outer).is_some_and(|blocks| blocks.iter().any(|b| b.id == own))
}

/// The blocks inside the subsystem blocks of `path`, entered one after another;
/// the flow's own for an empty path.
fn scope_blocks<'a>(flow: &'a Flow, path: &[impl AsRef<str>]) -> Option<&'a [Block]> {
    path.iter().try_fold(&flow.blocks[..], |blocks, id| {
        let block = blocks.iter().find(|b| b.id == id.as_ref())?;
        Some(&flow.subflow(block.subflow.as_deref()?)?.blocks[..])
    })
}

/// Does the run have a value for a block of this flow, or a message between
/// two of them?
fn fits(flow: &Flow, live: &Live) -> bool {
    let now = live.now();
    now.nodes.keys().any(|id| is_block(flow, id))
        || now.edges.keys().any(|key| {
            moonkale_live::ends(key)
                .is_some_and(|(a, b)| is_block(flow, a.block) && is_block(flow, b.block))
        })
}

/// The messages of the shown run and of the compared one, at the step shown.
fn messages(
    runs: &LiveRuns,
    flow: &Flow,
    chosen: &Chosen,
    at: Option<u64>,
) -> (Messages, Option<Messages>) {
    let Some(run) = &chosen.main else {
        return Default::default();
    };
    let step = run
        .steps(runs)
        .map(|(first, last)| at.map_or(last, |n| n.clamp(first, last)));
    let of = |run: &Source, at| run.values(runs, flow, at, |values| values.edges.clone());
    let other = chosen.against.as_ref().and_then(|other| of(other, step));
    (of(run, at).unwrap_or_default(), other)
}

/// What the messages need of a flow and its open scope: the ways through the
/// wires, and where each wire is drawn.
struct Built {
    wiring: Wiring,
    ends: BTreeMap<String, [[f32; 2]; 2]>,
}

/// [`Built`] for the flow as it is. The panel makes a new one when the flow,
/// the libraries or the open scope change; it is built when a run first has a
/// message, and then serves every step.
#[derive(Clone, Default)]
pub(crate) struct Layout(Rc<OnceCell<Built>>);

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Layout {
    fn built(&self, flow: &Flow, libs: &[FlowLibrary], inside: &[String]) -> &Built {
        self.0.get_or_init(|| Built {
            wiring: Wiring::new(flow),
            ends: crate::panel::wire_ends(flow, libs, inside),
        })
    }
}

/// The wires of the scope that is open: `inside` names the blocks entered.
fn scope_wires<'a>(flow: &'a Flow, inside: &[String]) -> &'a [Wire] {
    let Some((block, outer)) = inside.split_last() else {
        return &flow.wires;
    };
    scope_blocks(flow, outer)
        .and_then(|blocks| blocks.iter().find(|b| b.id == *block))
        .and_then(|b| flow.subflow(b.subflow.as_deref()?))
        .map_or(&[], |sub| &sub.wires)
}

/// What of the messages the open scope shows.
fn on_wires<'a>(
    wiring: &'a Wiring,
    flow: &'a Flow,
    (main, other): &'a (Messages, Option<Messages>),
    inside: &'a [String],
    selected: &'a (Vec<String>, Vec<String>),
    all: bool,
) -> Drawn<'a> {
    let asked = Asked {
        open: inside,
        wires: scope_wires(flow, inside),
        blocks: &selected.0,
        selected: &selected.1,
        all,
    };
    drawn(wiring, main, other.as_ref(), &asked)
}

/// What stands at one wire.
#[derive(Clone, Debug, PartialEq)]
struct WireMark {
    wire: String,
    x: f64,
    y: f64,
    /// A message here is no number.
    bad: bool,
    /// Each message's arrow and values, the compared run's and the difference.
    lines: Vec<(String, Option<String>, Option<String>)>,
    more: usize,
}

/// The labels and marks of the open scope's wires, at their middles.
fn wire_marks(drawn: &Drawn<'_>, ends: &BTreeMap<String, [[f32; 2]; 2]>) -> Vec<WireMark> {
    let labelled = drawn.labels.iter().map(|label| (label.wire, Some(label)));
    let only_bad = drawn
        .bad
        .iter()
        .filter(|wire| drawn.labels.iter().all(|l| l.wire != **wire))
        .map(|wire| (*wire, None));
    labelled
        .chain(only_bad)
        .filter_map(|(wire, label)| {
            let [from, to] = *ends.get(wire)?;
            let lines = label.map_or_else(Vec::new, |label| {
                let lines = label.lines.iter().map(|line| {
                    let way = if line.forward {
                        arrow(from, to)
                    } else {
                        arrow(to, from)
                    };
                    let main = line.main.map_or_else(|| "–".into(), describe);
                    (
                        format!("{way} {main}"),
                        line.other.map(describe),
                        line.main.zip(line.other).and_then(|(a, b)| delta(a, b)),
                    )
                });
                lines.collect()
            });
            Some(WireMark {
                wire: wire.into(),
                x: f64::from(from[0] + to[0]) / 2.0,
                y: f64::from(from[1] + to[1]) / 2.0,
                bad: drawn.bad.binary_search(&wire).is_ok(),
                lines,
                more: label.map_or(0, |l| l.more),
            })
        })
        .collect()
}

/// The runs of this flow, the live ones newest first, then the recorded ones;
/// the one shown and the one compared with it.
fn choose(runs: &LiveRuns, flow: &Flow, view: RunView) -> Chosen {
    let list = runs.list();
    // The list is newest first.
    let started = view
        .own
        .and_then(|own| list.iter().rev().find(|run| run.terminal == Some(own)))
        .map(|run| run.id);
    let waiting = view.own.is_some() && started.is_none() && view.choice != Choice::Nothing;
    let mut all: Vec<Source> = list
        .into_iter()
        .filter(|run| {
            Some(run.id) == started || runs.with(run.id, |live| fits(flow, live)) == Some(true)
        })
        .map(|run| Source {
            pick: Pick::Live(run.id),
            name: format!("{} #{}", run.title, run.id),
            state: run.state,
            data: Data::Live(run.id),
        })
        .collect();
    let newest = all.first().cloned();
    // A record that was put there since the choice was made.
    let mut new = [false; 2];
    for slot in [Slot::Shown, Slot::Compared] {
        let Some((put, past)) = runs.past(slot) else {
            continue;
        };
        if !past.has_block(|id| is_block(flow, id)) {
            continue;
        }
        new[slot as usize] = put > view.seen[slot as usize];
        all.push(Source {
            pick: Pick::Past(slot),
            name: past.title.clone(),
            state: recorded_state(&past.run.status),
            data: Data::Past(past),
        });
    }
    let find = |pick: Pick| all.iter().find(|r| r.pick == pick).cloned();
    let shown = || find(Pick::Past(Slot::Shown));
    let by_default = || {
        let compared = || find(Pick::Past(Slot::Compared));
        let own = started.and_then(|id| find(Pick::Live(id)));
        own.or_else(shown)
            .or_else(|| newest.clone())
            .or_else(compared)
    };
    let main = match view.choice {
        _ if new[Slot::Shown as usize] => shown(),
        Choice::Nothing => None,
        // A run that is gone gives way.
        Choice::Run(pick) => find(pick).or_else(by_default),
        Choice::Newest => by_default(),
    };
    let against = if new[Slot::Compared as usize] {
        find(Pick::Past(Slot::Compared))
    } else {
        view.against.and_then(find)
    };
    let against = against.filter(|a| main.as_ref().is_some_and(|m| m.pick != a.pick));
    Chosen {
        all,
        main,
        against,
        waiting,
    }
}

/// A program was started from the panel: its run is shown as soon as it says
/// something.
pub(crate) fn follow(view: Signal<RunView>, runs: &LiveRuns) {
    keep(view, runs, |v| {
        // Its run is a new one, so no step of it is gone back to.
        v.choice = Choice::Newest;
    });
}

/// Keeps what is chosen now, so that only a later record changes it.
fn keep(mut view: Signal<RunView>, runs: &LiveRuns, change: impl FnOnce(&mut RunView)) {
    let seen = [Slot::Shown, Slot::Compared].map(|s| runs.past(s).map_or(0, |(put, _)| put));
    view.with_mut(|v| {
        v.seen = seen;
        change(v);
    });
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

/// A block's values in one line: a belief as its mean and its standard
/// deviation, else the first two numbers by their names.
pub(crate) fn describe(fields: &BTreeMap<String, Number>) -> String {
    if let (Some(mean), Some(var)) = (fields.get("mean"), fields.get("var")) {
        return format!("{} ± {}", mean.short(), Number(var.0.sqrt()).short());
    }
    let mut out: Vec<String> = fields
        .iter()
        .take(2)
        .map(|(name, value)| format!("{name} {}", value.short()))
        .collect();
    if fields.len() > 2 {
        out.push("…".into());
    }
    out.join("  ")
}

/// What a block's values differ by: of their means, else of the first name
/// both have.
fn delta(main: &BTreeMap<String, Number>, other: &BTreeMap<String, Number>) -> Option<String> {
    let both = |name: &str| Some((name.to_string(), main.get(name)?.0 - other.get(name)?.0));
    let (name, by) = both("mean").or_else(|| main.keys().find_map(|name| both(name)))?;
    let sign = if by > 0.0 { "+" } else { "" };
    let name = if name == "mean" { "" } else { &name };
    Some(format!("Δ{name} {sign}{}", Number(by).short()))
}

/// A difference's name: the program's own for a parameter or a version, ours
/// for the rest.
fn what(ws: Workspace, difference: &Difference) -> String {
    let name = difference.what.as_str();
    match name {
        "kind" => t!(ws, L, "flow-run-kind"),
        "model" => t!(ws, L, "flow-run-model"),
        "seed" => t!(ws, L, "flow-run-seed"),
        _ => {
            let own = name.strip_prefix("param ");
            own.or_else(|| name.strip_prefix("environment "))
                .unwrap_or(name)
                .to_string()
        }
    }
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
    /// The flow's document: the files a run wrote are next to it.
    node: NodeId,
    /// The subsystem blocks entered, and the selected blocks and wires.
    inside: Vec<String>,
    selected: (Vec<String>, Vec<String>),
    layout: Layout,
) -> Element {
    let _ = version();
    let runs = live_runs(ws);
    let flow = flow.read();
    let Chosen {
        all,
        main,
        against,
        waiting,
    } = choose(&runs, &flow, viewed(ws, node, view()));
    let key = main.as_ref().map(Source::key);
    let at = key.and_then(|key| runs.cursor(key));
    if all.is_empty() && !waiting {
        return rsx! {};
    }
    let chosen = Chosen {
        all,
        main,
        against,
        waiting,
    };
    let said = messages(&runs, &flow, &chosen, at);
    let has_messages = !said.0.is_empty() || said.1.as_ref().is_some_and(|o| !o.is_empty());
    let (left_out, ambiguous) = if has_messages {
        let libs = ws.contrib.flow_libraries.read();
        let wiring = &layout.built(&flow, &libs, &inside).wiring;
        let drawn = on_wires(wiring, &flow, &said, &inside, &selected, view().messages);
        (drawn.left_out, drawn.ambiguous)
    } else {
        (0, 0)
    };
    let Chosen {
        all,
        main,
        against,
        waiting,
    } = chosen;
    let outputs = main
        .as_ref()
        .map(|run| run.outputs(&runs))
        .unwrap_or_default();
    let shown = main.as_ref().and_then(|run| {
        let (first, last) = run.steps(&runs)?;
        let step = at.map_or(last, |n| n.clamp(first, last));
        // The other run's numbers at the same step.
        let other = against.as_ref().and_then(|other| {
            other.values(&runs, &flow, Some(step), |values| values.scalars.clone())
        });
        let scalars = run.values(&runs, &flow, at.map(|_| step), |values| {
            let first = values.scalars.iter().take(SCALARS);
            first
                .map(|(name, value)| {
                    let mut text = format!("{name} {}", value.short());
                    if let Some(was) = other.as_ref().and_then(|o| o.get(name)) {
                        text =
                            format!("{text} ({})", t!(ws, L, "flow-run-vs", value = was.short()));
                    }
                    text
                })
                .collect::<Vec<_>>()
        })?;
        Some((first, last, step, scalars))
    });
    let differ = match (&main, &against) {
        (Some(a), Some(b)) => a.head(&runs).zip(b.head(&runs)),
        _ => None,
    };
    let differ = differ.map(|(a, b)| differences(&a, &b)).unwrap_or_default();
    let state = |state: &State| match state {
        State::Running => t!(ws, L, "flow-run-running"),
        State::Done => t!(ws, L, "flow-run-done"),
        State::Failed(message) => t!(ws, L, "flow-run-failed", error = message.clone()),
        State::Lost => t!(ws, L, "flow-run-lost"),
    };
    let kind = match main.as_ref().map(|run| &run.state) {
        Some(State::Running) => "running",
        Some(State::Done) => "done",
        Some(State::Failed(_)) => "failed",
        Some(State::Lost) => "lost",
        None => "none",
    };
    let step_now = shown.as_ref().map(|s| s.2.to_string());
    let recorded = main.as_ref().map(|run| matches!(run.data, Data::Past(_)));
    let (for_main, for_against) = (runs.clone(), runs.clone());
    let (for_step, for_follow) = (runs.clone(), runs.clone());
    rsx! {
        div { class: "mk-flow-run", "data-state": kind, "data-step": step_now,
            "data-recorded": recorded.map(|r| r.to_string()),
            // A key pressed here is the slider's or the list's, not the canvas's.
            onkeydown: moonkale_ext_api::crash::event(move |e: KeyboardEvent| {
                if !moonkale_ext_api::keys::primary(&e.modifiers()) { e.stop_propagation(); }
            }),
            select { class: "mk-flow-run-list", title: t!(ws, L, "flow-run-title"), "aria-label": t!(ws, L, "flow-run"),
                onchange: moonkale_ext_api::crash::event(move |e: FormEvent| {
                    let choice = Pick::parse(&e.value()).map_or(Choice::Nothing, Choice::Run);
                    keep(view, &for_main, |v| v.choice = choice);
                }),
                option { value: "", selected: main.is_none(), {t!(ws, L, "flow-run-none")} }
                for run in all.iter() {
                    option { key: "{run.pick.value()}", value: "{run.pick.value()}", selected: main.as_ref().is_some_and(|c| c.pick == run.pick), "{run.name}" }
                }
            }
            if main.is_some() && all.len() > 1 {
                label { class: "mk-flow-run-against", {t!(ws, L, "flow-run-against")}
                    select { class: "mk-flow-run-list mk-flow-run-other", "aria-label": t!(ws, L, "flow-run-against"),
                        onchange: moonkale_ext_api::crash::event(move |e: FormEvent| {
                            let against = Pick::parse(&e.value());
                            keep(view, &for_against, |v| v.against = against);
                        }),
                        option { value: "", selected: against.is_none(), {t!(ws, L, "flow-run-against-none")} }
                        for run in all.iter().filter(|r| main.as_ref().is_none_or(|m| m.pick != r.pick)) {
                            option { key: "{run.pick.value()}", value: "{run.pick.value()}", selected: against.as_ref().is_some_and(|c| c.pick == run.pick), "{run.name}" }
                        }
                    }
                }
            }
            if let (Some(run), Some((first, last, step, scalars))) = (main.as_ref(), shown) {
                span { class: "mk-flow-run-state", {state(&run.state)} }
                input { r#type: "range", class: "mk-flow-run-step", min: "{first}", max: "{last}", step: "1", value: "{step}",
                    title: t!(ws, L, "flow-run-step-title"), "aria-label": t!(ws, L, "flow-run-step-title"),
                    disabled: first == last,
                    oninput: moonkale_ext_api::crash::event(move |e: FormEvent| {
                        if let (Ok(n), Some(key)) = (e.value().parse::<u64>(), key) {
                            // The end of the slider is the run itself again.
                            for_step.set_cursor(key, (n < last).then_some(n));
                        }
                    }),
                }
                span { class: "mk-flow-run-at", {t!(ws, L, "flow-run-step", step = step.to_string(), last = last.to_string())} }
                if at.is_some() {
                    button { class: "mk-btn mk-flow-run-follow", title: t!(ws, L, "flow-run-follow-title"),
                        onclick: moonkale_ext_api::crash::event(move |_| if let Some(key) = key { for_follow.set_cursor(key, None) }),
                        {t!(ws, L, "flow-run-follow")}
                    }
                }
                for text in scalars { span { key: "{text}", class: "mk-flow-run-scalar", "{text}" } }
                if has_messages {
                    label { class: "mk-flow-run-against", title: t!(ws, L, "flow-run-messages-title"),
                        input { r#type: "checkbox", class: "mk-flow-run-messages", checked: view().messages,
                            onchange: moonkale_ext_api::crash::event({
                                let runs = runs.clone();
                                move |e: FormEvent| {
                                    let on = e.checked();
                                    keep(view, &runs, |v| v.messages = on);
                                }
                            }),
                        }
                        {t!(ws, L, "flow-run-messages")}
                    }
                }
                if left_out > 0 {
                    span { class: "mk-flow-run-scalar mk-flow-run-left-out", role: "status", {t!(ws, L, "flow-run-messages-left-out", n = left_out.to_string())} }
                }
                if ambiguous > 0 {
                    span { class: "mk-flow-run-scalar mk-flow-run-ambiguous", role: "status", title: t!(ws, L, "flow-run-messages-ambiguous-title"), {t!(ws, L, "flow-run-messages-ambiguous", n = ambiguous.to_string())} }
                }
                for d in differ.iter().take(DIFFERENCES) {
                    {
                        let name = what(ws, d);
                        let (main, other) = (d.left.clone().unwrap_or_else(|| "–".into()), d.right.clone().unwrap_or_else(|| "–".into()));
                        rsx! {
                            span { key: "{d.what}", class: "mk-flow-run-differs", "data-what": "{d.what}", title: "{name}: {main} ≠ {other}", "{name}: {main} ≠ {other}" }
                        }
                    }
                }
                if differ.len() > DIFFERENCES {
                    span { class: "mk-flow-run-scalar", "…" }
                }
            }
            if waiting {
                span { class: "mk-flow-run-waiting", role: "status", {t!(ws, L, "flow-run-waiting")} }
            }
            for output in outputs.into_iter().take(OUTPUTS) {
                button { key: "{output.path}", class: "mk-btn mk-flow-run-output", title: "{output.path}",
                    onclick: moonkale_ext_api::crash::event({
                        let path = output.path.clone();
                        move |_| moonkale_ext_api::crash::spawn(open_output(ws, node, path.clone()))
                    }),
                    {t!(ws, L, "flow-run-open", name = output.name.clone())}
                }
            }
        }
    }
}

/// A path a run named, from the flow's folder; `None` if it leaves it. It was
/// written by the program, so it is not trusted.
fn beside(flow_key: &str, path: &str) -> Option<String> {
    let path = path.strip_prefix("./").unwrap_or(path);
    let inside = |part: &str| !matches!(part, "" | "." | "..") && !part.contains(['\\', ':']);
    if !path.split('/').all(inside) {
        return None;
    }
    Some(match flow_key.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{path}"),
        None => path.to_string(),
    })
}

/// Opens a file a run wrote.
async fn open_output(mut ws: Workspace, flow: NodeId, path: String) {
    let Some(doc) = ws.document(flow) else { return };
    let (source, key) = {
        let d = doc.peek();
        (d.node.source.clone(), d.node.native_key.clone())
    };
    let found = match beside(&key, &path) {
        Some(rel) => ws.node_at_path(&source, &rel).await,
        None => None,
    };
    match found {
        Some(node) => {
            let _ = ws.open_node(node).await;
        }
        None => ws.set_status(t!(ws, L, "flow-run-no-file", path = path)),
    }
}

/// What stands above one block: its values, and the compared run's with the
/// difference.
#[derive(Clone, Debug, PartialEq)]
struct BlockLabel {
    id: String,
    x: f64,
    y: f64,
    text: String,
    other: Option<String>,
    delta: Option<String>,
}

/// The labels of the blocks that one of the two runs has a value for, in the
/// scope that is open: `inside` names the subsystem blocks entered.
fn labels(
    runs: &LiveRuns,
    flow: &Flow,
    libs: &[FlowLibrary],
    chosen: &Chosen,
    at: Option<u64>,
    inside: &[String],
) -> Vec<BlockLabel> {
    let Some(run) = &chosen.main else {
        return Vec::new();
    };
    let step = run
        .steps(runs)
        .map(|(first, last)| at.map_or(last, |n| n.clamp(first, last)));
    let other = chosen
        .against
        .as_ref()
        .and_then(|other| other.values(runs, flow, step, |values| values.nodes.clone()));
    let labels = run.values(runs, flow, at, |values| {
        let open = scope_blocks(flow, inside).unwrap_or_default();
        let blocks = open.iter().filter_map(|b| {
            let id = inside
                .iter()
                .chain([&b.id])
                .cloned()
                .collect::<Vec<_>>()
                .join("/");
            let fields = values.nodes.get(&id);
            let was = other.as_ref().and_then(|o| o.get(&id));
            if fields.is_none() && was.is_none() {
                return None;
            }
            Some(BlockLabel {
                id,
                x: b.x,
                y: b.y - above(flow, b, libs) - 4.0,
                text: fields.map_or_else(|| "–".into(), describe),
                other: was.map(describe),
                delta: fields.zip(was).and_then(|(a, b)| delta(a, b)),
            })
        });
        blocks.collect::<Vec<_>>()
    });
    labels.unwrap_or_default()
}

/// The values, above their blocks; for the canvas layer, in its coordinates.
/// A closed subsystem shows nothing of what is inside it.
#[component]
pub(crate) fn RunValues(
    ws: Workspace,
    flow: Signal<Flow>,
    version: Signal<u64>,
    view: Signal<RunView>,
    node: NodeId,
    /// The subsystem blocks entered, outermost first.
    inside: Vec<String>,
    /// The selected blocks and wires.
    selected: (Vec<String>, Vec<String>),
    layout: Layout,
) -> Element {
    let _ = version();
    let runs = live_runs(ws);
    let flow = flow.read();
    let chosen = choose(&runs, &flow, viewed(ws, node, view()));
    let libs = ws.contrib.flow_libraries.read();
    let at = chosen.main.as_ref().and_then(|run| runs.cursor(run.key()));
    let said = messages(&runs, &flow, &chosen, at);
    let marks = if said.0.is_empty() && said.1.is_none() {
        Vec::new()
    } else {
        let built = layout.built(&flow, &libs, &inside);
        let drawn = on_wires(
            &built.wiring,
            &flow,
            &said,
            &inside,
            &selected,
            view().messages,
        );
        wire_marks(&drawn, &built.ends)
    };
    rsx! {
        for mark in marks {
            div { key: "w{mark.wire}", class: "mk-flow-run-wire", "data-wire": "{mark.wire}", "data-bad": "{mark.bad}", style: "left:{mark.x}px;top:{mark.y}px;",
                title: if mark.bad { t!(ws, L, "flow-run-message-bad") },
                for (i, (text, other, delta)) in mark.lines.iter().enumerate() {
                    div { key: "{i}", class: "mk-flow-run-message",
                        "{text}"
                        if let Some(other) = other {
                            div { class: "mk-flow-run-was",
                                {t!(ws, L, "flow-run-vs", value = other.clone())}
                                if let Some(delta) = delta { span { class: "mk-flow-run-delta", "{delta}" } }
                            }
                        }
                    }
                }
                if mark.more > 0 { div { class: "mk-flow-run-was", "+{mark.more}" } }
            }
        }
        for label in labels(&runs, &flow, &libs, &chosen, at, &inside) {
            div { key: "{label.id}", class: "mk-flow-run-value", "data-block": "{label.id}", style: "left:{label.x}px;top:{label.y}px;",
                "{label.text}"
                if let Some(other) = &label.other {
                    div { class: "mk-flow-run-was",
                        {t!(ws, L, "flow-run-vs", value = other.clone())}
                        if let Some(delta) = &label.delta { span { class: "mk-flow-run-delta", "{delta}" } }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_ext_api::flow::{BlockKind, Port, PortType, Subflow};
    use moonkale_state::runs::{RunId, Series};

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

    fn past(id: u64, block: &str, mean: f64) -> Past {
        let mut series = Series::default();
        series.push(1, mean);
        Past {
            run: Run::new(RunId::new(id, 0), "example", "old", "w"),
            title: "old".into(),
            series: [(format!("{block}.mean"), series)].into(),
        }
    }

    fn picks(runs: &LiveRuns, flow: &Flow, view: RunView) -> (Option<Pick>, Option<Pick>) {
        let chosen = choose(runs, flow, view);
        (chosen.main.map(|r| r.pick), chosen.against.map(|r| r.pick))
    }

    fn view(choice: Choice) -> RunView {
        RunView {
            choice,
            ..RunView::default()
        }
    }

    #[test]
    fn a_flow_shows_the_newest_run_that_knows_its_blocks() {
        let runs = LiveRuns::default();
        let flow = flow(&["x", "y"]);
        let first = Pick::Live(run(&runs, "x"));
        let second = Pick::Live(run(&runs, "y"));
        run(&runs, "elsewhere");
        let chosen = |choice| picks(&runs, &flow, view(choice)).0;
        assert_eq!(choose(&runs, &flow, view(Choice::Newest)).all.len(), 2);
        assert_eq!(chosen(Choice::Newest), Some(second));
        assert_eq!(chosen(Choice::Run(first)), Some(first));
        assert_eq!(chosen(Choice::Run(Pick::Live(99))), Some(second));
        assert_eq!(chosen(Choice::Nothing), None);
    }

    #[test]
    fn a_record_is_shown_over_an_earlier_choice_and_compared() {
        let runs = LiveRuns::default();
        let flow = flow(&["x"]);
        let live = Pick::Live(run(&runs, "x"));
        let (shown, compared) = (Pick::Past(Slot::Shown), Pick::Past(Slot::Compared));
        runs.put(Slot::Shown, Some(past(1, "elsewhere", 0.0)));
        assert_eq!(
            picks(&runs, &flow, view(Choice::Newest)),
            (Some(live), None)
        );
        runs.put(Slot::Shown, Some(past(1, "x", 1.0)));
        assert_eq!(picks(&runs, &flow, view(Choice::Nothing)).0, Some(shown));
        // A choice made while it was there stands, until another is put.
        let mut chosen = view(Choice::Run(live));
        chosen.seen = [runs.past(Slot::Shown).unwrap().0, 0];
        assert_eq!(picks(&runs, &flow, chosen).0, Some(live));
        runs.put(Slot::Compared, Some(past(2, "x", 4.0)));
        assert_eq!(picks(&runs, &flow, chosen), (Some(live), Some(compared)));
        assert_eq!(
            picks(&runs, &flow, view(Choice::Newest)),
            (Some(shown), Some(compared))
        );
        let chosen = choose(&runs, &flow, view(Choice::Newest));
        let labels = labels(&runs, &flow, &[], &chosen, None, &[]);
        assert_eq!(labels[0].text, "mean 1.000");
        assert_eq!(labels[0].other.as_deref(), Some("mean 4.000"));
        assert_eq!(labels[0].delta.as_deref(), Some("Δ -3.000"));
        // The same record is never in both places.
        runs.put(Slot::Shown, Some(past(2, "x", 4.0)));
        assert!(runs.past(Slot::Compared).is_none());
        runs.forget(RunId::new(2, 0));
        assert!(runs.past(Slot::Shown).is_none());
    }

    #[test]
    fn the_run_started_here_is_shown_whatever_it_sends() {
        let runs = LiveRuns::default();
        let flow = flow(&["x"]);
        let old = Pick::Live(run(&runs, "x"));
        let mut chosen = view(Choice::Newest);
        chosen.own = Some(7);
        assert!(choose(&runs, &flow, chosen).waiting);
        assert_eq!(picks(&runs, &flow, chosen).0, Some(old));
        // A run of another terminal is not the flow's.
        run(&runs, "elsewhere");
        assert!(choose(&runs, &flow, chosen).waiting);
        let mut own_tap = runs.tap_of(7);
        own_tap.feed(b"{\"moonkale\":\"start\",\"v\":1,\"kind\":\"example\"}\n");
        let own = Pick::Live(runs.list()[0].id);
        run(&runs, "x");
        assert!(!choose(&runs, &flow, chosen).waiting);
        assert_eq!(picks(&runs, &flow, chosen).0, Some(own));
    }

    /// A flow with a subsystem `sub` that holds `x` and, one level down, `y`.
    fn nested() -> Flow {
        let block = |id: &str, subflow: Option<&str>| Block {
            id: id.into(),
            subflow: subflow.map(Into::into),
            ..Default::default()
        };
        let sub = |id: &str, blocks| Subflow {
            id: id.into(),
            blocks,
            ..Default::default()
        };
        Flow {
            blocks: vec![block("sub", Some("outer")), block("z", None)],
            subflows: vec![
                sub(
                    "outer",
                    vec![block("x", None), block("deeper", Some("inner"))],
                ),
                sub("inner", vec![block("y", None)]),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn a_block_inside_a_subsystem_is_named_by_the_blocks_down_to_it() {
        let flow = nested();
        for id in ["z", "sub", "sub/x", "sub/deeper/y"] {
            assert!(is_block(&flow, id), "{id}");
        }
        // Not by the subflow's id, nor without the way down.
        for id in ["x", "outer/x", "sub/y", "z/x", "sub/", "/x", ""] {
            assert!(!is_block(&flow, id), "{id}");
        }
    }

    #[test]
    fn inner_values_stand_on_the_blocks_of_the_open_subsystem() {
        let flow = nested();
        let runs = LiveRuns::default();
        run(&runs, "sub/deeper/y");
        let chosen = choose(&runs, &flow, RunView::default());
        let shown = |inside: &[&str]| {
            let inside: Vec<String> = inside.iter().map(|id| id.to_string()).collect();
            let labels = labels(&runs, &flow, &[], &chosen, None, &inside);
            labels.into_iter().map(|l| l.id).collect::<Vec<_>>()
        };
        assert!(shown(&[]).is_empty(), "a closed subsystem shows nothing");
        assert!(shown(&["sub"]).is_empty());
        assert_eq!(shown(&["sub", "deeper"]), ["sub/deeper/y"]);
    }

    /// One step on a flow of 1,000 wires, both ways on each, every label on.
    /// `cargo test --release -p moonkale-editor-flow -- --ignored --nocapture thousand`
    #[test]
    #[ignore = "a measurement"]
    fn a_step_on_a_thousand_wires() {
        let (flow, libs, said) = thousand();
        let inside = Vec::new();
        let selected = Default::default();
        let layout = Layout::default();
        let started = std::time::Instant::now();
        let built = layout.built(&flow, &libs, &inside);
        println!("built once per change of the flow: {:?}", started.elapsed());
        let started = std::time::Instant::now();
        for _ in 0..10 {
            // The bar, then the labels.
            let bar = on_wires(&built.wiring, &flow, &said, &inside, &selected, true);
            let drawn = on_wires(&built.wiring, &flow, &said, &inside, &selected, true);
            let marks = wire_marks(&drawn, &built.ends);
            assert_eq!((bar.left_out, marks.len()), (900, 100));
        }
        println!("one step: {:?}", started.elapsed() / 10);
    }

    fn thousand() -> (Flow, Vec<FlowLibrary>, (Messages, Option<Messages>)) {
        let port = |name: &str| Port {
            name: name.into(),
            ty: PortType::Any,
            required: false,
        };
        let libs = vec![FlowLibrary {
            id: "t",
            name: "Test",
            language: "none",
            codegen: None,
            blocks: vec![BlockKind {
                id: "n".into(),
                name: "Node".into(),
                inputs: vec![port("in")],
                outputs: vec![port("out")],
                ..Default::default()
            }],
        }];
        let mut flow = Flow::default();
        for i in 0..=1000 {
            flow.blocks.push(Block {
                id: format!("n{i}"),
                kind: "t/n".into(),
                x: f64::from(i % 40) * 120.0,
                y: f64::from(i / 40) * 100.0,
                ..Default::default()
            });
        }
        let mut said = Messages::new();
        for i in 0..1000 {
            let (a, b) = (format!("n{i}"), format!("n{}", i + 1));
            flow.wires.push(Wire {
                id: format!("w{i}"),
                from_block: a.clone(),
                from_port: "out".into(),
                to_block: b.clone(),
                to_port: "in".into(),
                direction: None,
            });
            for key in [format!("{a}>{b}"), format!("{b}>{a}")] {
                said.insert(key, [("mean".to_string(), Number(1.0))].into());
            }
        }
        (flow, libs, (said, None))
    }

    #[test]
    fn a_runs_files_stay_beside_the_flow() {
        assert_eq!(
            beside("a/b.flow.json", "out/x.csv").as_deref(),
            Some("a/out/x.csv")
        );
        assert_eq!(beside("b.flow.json", "./x.csv").as_deref(), Some("x.csv"));
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../../x",
            "C:/x",
            "a\\x",
            "a//b",
        ] {
            assert_eq!(beside("a/b.flow.json", bad), None, "{bad:?}");
        }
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
            assert_eq!(Number(n).short(), text);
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
