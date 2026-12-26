//! The panel: the session's runs, and what one was started with and came to.

use crate::keep::{self, Parts, KEEP};
use crate::{RunsState, CSS, L};
use dioxus::prelude::*;
use moonkale_ext_api::crash::event;
use moonkale_ext_api::workspace::now_ms;
use moonkale_ext_api::{t, Workspace};
use moonkale_live::{LiveRuns, Number, Past, Slot};
use moonkale_state::runs::{Run, RunId, RunStatus, Series};

/// A stretch of time in its largest unit.
fn stretch(ws: Workspace, ms: u64) -> String {
    let s = ms / 1000;
    match s {
        ..60 => t!(ws, L, "runs-seconds", n = s),
        60..3600 => t!(ws, L, "runs-minutes", n = s / 60),
        3600..86_400 => t!(ws, L, "runs-hours", n = s / 3600),
        _ => t!(ws, L, "runs-days", n = s / 86_400),
    }
}

/// How the run stands, as a word for the style and one for people.
fn state(ws: Workspace, run: &Run, now: u64) -> (&'static str, String) {
    match &run.status {
        RunStatus::Running if run.is_silent(now) => ("lost", t!(ws, L, "runs-lost")),
        RunStatus::Running => ("running", t!(ws, L, "runs-running")),
        RunStatus::Done => ("done", t!(ws, L, "runs-done")),
        RunStatus::Failed { .. } => ("failed", t!(ws, L, "runs-failed")),
        RunStatus::Cancelled => ("cancelled", t!(ws, L, "runs-cancelled")),
        RunStatus::Lost => ("lost", t!(ws, L, "runs-lost")),
    }
}

/// What it was started with, by name.
fn facts(ws: Workspace, run: &Run) -> Vec<(String, String)> {
    let mut all = vec![(t!(ws, L, "runs-kind"), run.kind.clone())];
    all.extend(
        run.model
            .iter()
            .map(|m| (t!(ws, L, "runs-model"), m.clone())),
    );
    all.extend(
        run.seed
            .iter()
            .map(|s| (t!(ws, L, "runs-seed"), s.to_string())),
    );
    all.extend(run.params.iter().map(|(name, value)| {
        let text = value.as_str().map(str::to_string);
        (name.clone(), text.unwrap_or_else(|| value.to_string()))
    }));
    all.extend(run.environment.iter().map(|(n, v)| (n.clone(), v.clone())));
    all
}

/// The smallest and the largest value, which a long series keeps too.
fn range(series: &Series) -> Option<(f64, f64)> {
    let both = series.buckets.iter().map(|b| (b.min, b.max));
    both.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The place a record is in, where the flows show it.
fn slot_of(runs: &LiveRuns, id: RunId) -> Option<Slot> {
    [Slot::Shown, Slot::Compared]
        .into_iter()
        .find(|slot| runs.past(*slot).is_some_and(|(_, past)| past.run.id == id))
}

/// Reads a run's series and puts it where the flows show it.
fn show_on_flow(
    mut ws: Workspace,
    runs: LiveRuns,
    session: String,
    run: Run,
    slot: Slot,
    mut put: Signal<u32>,
) {
    let when = stretch(ws, now_ms().saturating_sub(run.id.started_ms()));
    let title = t!(
        ws,
        L,
        "runs-on-flow-name",
        name = run.title.clone(),
        when = when
    );
    moonkale_ext_api::crash::spawn(async move {
        let Some(store) = ws.host_state() else { return };
        match keep::parts(store, &session, run.id).await {
            Ok((_, series)) if series.is_empty() => {
                ws.set_status(t!(ws, L, "runs-on-flow-empty"));
            }
            Ok((_, series)) => {
                runs.put(slot, Some(Past { run, title, series }));
                put += 1;
                ws.set_status(t!(ws, L, "runs-on-flow-hint"));
            }
            Err(error) => ws.set_status(t!(ws, L, "runs-not-read", error = error)),
        }
    });
}

#[component]
pub fn RunsPanel(ws: Workspace, state: RunsState) -> Element {
    let mut ws = ws;
    let mut tick = state.tick;
    let mut chosen = use_signal(|| None::<RunId>);
    let mut deleting = use_signal(|| None::<RunId>);
    let live = use_hook(|| ws.shared_state(LiveRuns::default));
    // Which records the flows show; a `LiveRuns` is no signal.
    let mut put = use_signal(|| 0_u32);
    let _ = put();
    let runs = moonkale_ext_api::crash::use_resource(move || async move {
        let _ = tick();
        let session = ws.saved_sessions.active.read().clone();
        let store = ws.host_state().ok_or_else(|| "no store".to_string())?;
        Ok::<_, String>((session.clone(), keep::list(store, &session).await?))
    });
    // One change at a time; the list is read again after it.
    let mut change = move |session: String, id: RunId, pinned: Option<bool>| {
        deleting.set(None);
        moonkale_ext_api::crash::spawn(async move {
            let Some(store) = ws.host_state() else { return };
            let done = match pinned {
                Some(pinned) => keep::pin(store, &session, id, pinned).await,
                None => keep::delete(store, &session, id).await,
            };
            if let Err(error) = done {
                ws.set_status(t!(ws, L, "runs-not-written", error = error));
            }
            tick += 1;
        });
    };
    let now = now_ms();
    let loaded = runs.read();
    let (session, list) = match &*loaded {
        None => (String::new(), None),
        Some(Err(_)) => (String::new(), None),
        Some(Ok((session, list))) => (session.clone(), Some(list)),
    };
    rsx! {
        moonkale_ext_api::Stylesheet { href: CSS }
        div { class: "mk-runs", "data-count": list.map(|l| l.len().to_string()),
            if let Some(Err(error)) = &*loaded {
                p { role: "alert", {t!(ws, L, "runs-not-read", error = error.clone())} }
            }
            if list.is_some_and(|l| l.is_empty()) {
                p { class: "mk-muted", {t!(ws, L, "runs-empty")} }
            }
            ul { class: "mk-runs-list",
                for run in list.into_iter().flatten() {
                    {
                        let id = run.id;
                        let (kind, word) = self::state(ws, run, now);
                        let took = run.ended_ms.map(|end| stretch(ws, end.saturating_sub(id.started_ms())));
                        let is_chosen = chosen() == Some(id);
                        let (pinned, over) = (run.pinned, kind != "running");
                        let (for_pin, for_delete) = (session.clone(), session.clone());
                        let on_flow = slot_of(&live, id);
                        let forget = live.clone();
                        // A button takes the record away again when it put it.
                        let toggle = |slot: Slot| {
                            let (live, session, run) = (live.clone(), session.clone(), run.clone());
                            move |_| {
                                if on_flow == Some(slot) {
                                    live.put(slot, None);
                                    put += 1;
                                } else {
                                    show_on_flow(ws, live.clone(), session.clone(), run.clone(), slot, put);
                                }
                            }
                        };
                        rsx! {
                            li { key: "{id.0}", class: "mk-runs-run", "data-state": kind, "data-pinned": "{pinned}",
                                button { class: "mk-runs-head", "aria-expanded": "{is_chosen}",
                                    onclick: event(move |_| { deleting.set(None); chosen.set((!is_chosen).then_some(id)); }),
                                    span { class: "mk-runs-name", "{run.title}" }
                                    span { class: "mk-runs-state", "{word}" }
                                    span { class: "mk-muted",
                                        {t!(ws, L, "runs-ago", when = stretch(ws, now.saturating_sub(id.started_ms())))}
                                        if let Some(took) = took { " · " {t!(ws, L, "runs-took", time = took)} }
                                        if pinned { " · " {t!(ws, L, "runs-pinned")} }
                                    }
                                }
                                if is_chosen {
                                    RunDetails { ws, session: session.clone(), run: run.clone() }
                                    div { class: "mk-runs-actions",
                                        button { class: "mk-btn mk-btn-mini mk-runs-show", "aria-pressed": "{on_flow == Some(Slot::Shown)}", title: t!(ws, L, "runs-show-on-flow-title"),
                                            onclick: event(toggle(Slot::Shown)), {t!(ws, L, "runs-show-on-flow")}
                                        }
                                        button { class: "mk-btn mk-btn-mini mk-runs-compare", "aria-pressed": "{on_flow == Some(Slot::Compared)}", title: t!(ws, L, "runs-compare-title"),
                                            onclick: event(toggle(Slot::Compared)), {t!(ws, L, "runs-compare")}
                                        }
                                        button { class: "mk-btn mk-btn-mini mk-runs-pin", disabled: !over, title: t!(ws, L, "runs-pin-title", keep = KEEP),
                                            onclick: event(move |_| change(for_pin.clone(), id, Some(!pinned))),
                                            if pinned { {t!(ws, L, "runs-unpin")} } else { {t!(ws, L, "runs-pin")} }
                                        }
                                        if deleting() == Some(id) {
                                            button { class: "mk-btn mk-btn-mini mk-btn-danger mk-runs-delete-yes",
                                                onclick: event({
                                                    let forget = forget.clone();
                                                    move |_| {
                                                        forget.forget(id);
                                                        change(for_delete.clone(), id, None);
                                                    }
                                                }),
                                                {t!(ws, L, "runs-delete-yes")}
                                            }
                                            button { class: "mk-btn mk-btn-mini", onclick: event(move |_| deleting.set(None)), {t!(ws, L, "runs-delete-no")} }
                                        } else {
                                            button { class: "mk-btn mk-btn-mini mk-runs-delete", disabled: !over, title: t!(ws, L, "runs-delete-title"),
                                                onclick: event(move |_| deleting.set(Some(id))), {t!(ws, L, "runs-delete")}
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if list.is_some_and(|l| !l.is_empty()) {
                p { class: "mk-muted", {t!(ws, L, "runs-kept", keep = KEEP)} }
            }
        }
    }
}

#[component]
fn RunDetails(ws: Workspace, session: String, run: Run) -> Element {
    let id = run.id;
    let parts = moonkale_ext_api::crash::use_resource(use_reactive!(|session, run| async move {
        let _ = &run.ended_ms;
        let store = ws.host_state().ok_or_else(|| "no store".to_string())?;
        keep::parts(store, &session, id).await
    }));
    let parts = parts.read();
    let none = Parts::default();
    let (steps, series) = match &*parts {
        Some(Ok(parts)) => parts,
        _ => &none,
    };
    rsx! {
        div { class: "mk-runs-details",
            if let RunStatus::Failed { message } = &run.status {
                p { class: "mk-runs-message", "{message}" }
            }
            dl {
                for (i, (name, value)) in facts(ws, &run).into_iter().enumerate() {
                    div { key: "{i}", dt { "{name}" } dd { "{value}" } }
                }
            }
            if let Some(Err(error)) = &*parts {
                p { role: "alert", {t!(ws, L, "runs-not-read", error = error.clone())} }
            }
            if !series.is_empty() {
                table { class: "mk-runs-series",
                    thead { tr {
                        th { {t!(ws, L, "runs-value")} }
                        th { {t!(ws, L, "runs-last")} }
                        th { {t!(ws, L, "runs-range")} }
                    } }
                    tbody {
                        for (name, s) in series {
                            tr { key: "{name}", "data-series": "{name}",
                                td { "{name}"
                                    if let Some(bad) = s.first_bad {
                                        " " span { class: "mk-runs-bad", {t!(ws, L, "runs-bad", step = bad.to_string())} }
                                    }
                                }
                                td { {s.value().map(|v| Number(v).short()).unwrap_or_default()} }
                                td { {range(s).map(|(a, b)| format!("{} – {}", Number(a).short(), Number(b).short())).unwrap_or_default()} }
                            }
                        }
                    }
                }
            }
            if !run.outputs.is_empty() {
                h3 { {t!(ws, L, "runs-outputs")} }
                ul { for output in run.outputs.iter() { li { key: "{output.path}", "{output.name} " span { class: "mk-muted", "{output.path}" } } } }
            }
            for (n, step) in steps {
                if !step.log.is_empty() { pre { key: "{n}", class: "mk-runs-log", "{step.log}" } }
            }
        }
    }
}
