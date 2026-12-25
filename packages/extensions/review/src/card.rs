//! One card in the main area: asked, then shown and graded.

use crate::desk::DeskHandle;
use crate::fetch::address;
use crate::side::in_days;
use crate::{Asking, Last, ReviewState, CSS, L};
use dioxus::prelude::*;
use moonkale_ext_api::crash::event;
use moonkale_ext_api::media::math::KATEX_DIR;
use moonkale_ext_api::workspace::now_ms;
use moonkale_ext_api::{t, Workspace};
use moonkale_learning::events::Answer;
use moonkale_learning::html::{rebuild, Asked};
use moonkale_learning::items::Card;
use moonkale_learning::queue::is_changed;

/// Counts the time the window is in view, for `ms` of an answer.
const CLOCK: &str = "const c = window.moonkaleReview ??= (() => { const c = { sum: 0, since: 0 }; \
    document.addEventListener('visibilitychange', () => { const now = performance.now(); \
    if (document.hidden) { if (c.since) c.sum += now - c.since; c.since = 0; } else c.since ||= now; }); return c; })(); ";

/// Each token of the sites' code has a colour for light and one for dark. Not in `review.css`: the
/// build rewrites `light-dark()` there into something that does not see the app's colour scheme.
const CODE: &str =
    ".mk-review-text code span { color: light-dark(var(--shiki-light), var(--shiki-dark)); }";

#[component]
pub fn CardPanel(ws: Workspace, state: ReviewState) -> Element {
    let handle = state.use_desk(ws);
    let mut again = use_signal(|| false);
    let mut last = state.last;
    let desk = state.desk.read();
    let queue = desk.queue();
    let one = match &*state.asking.read() {
        Some(Asking::One(id)) => desk.cards.iter().find(|c| c.id == *id).cloned(),
        _ => None,
    };
    let single = one.is_some();
    let first = queue.first().copied();
    let put_off = !single && first.is_some_and(|a| a.put_off) && !again();
    let asked = one.or_else(|| first.map(|a| desk.cards[a.card].clone()));
    // an answer makes a new card of the same one
    let key = asked.as_ref().map(|c| {
        let seen = desk.events.len();
        format!("{}/{seen}", c.id)
    });
    rsx! {
        moonkale_ext_api::Stylesheet { href: CSS }
        moonkale_ext_api::StylesheetUrl { href: format!("{KATEX_DIR}/katex.min.css") }
        style { {CODE} }
        div { class: "mk-review", "data-left": "{queue.len()}",
            if let Some(Last { event: id, said }) = last() {
                p { class: "mk-review-said", role: "status",
                    "{said} "
                    button { class: "mk-btn mk-btn-mini mk-review-undo", disabled: desk.busy, onclick: event(move |_| {
                        let id = id.clone();
                        handle.run(async move { handle.undo(id).await?; last.set(None); Ok(()) });
                    }), {t!(ws, L, "review-undo")} }
                }
            }
            if !desk.said.is_empty() { p { class: "mk-review-said", role: "alert", "{desk.said}" } }
            if !desk.loaded {
                p { class: "mk-muted", {t!(ws, L, "review-loading")} }
            } else if put_off {
                h1 { {t!(ws, L, "review-put-off", n = queue.len())} }
                p { {t!(ws, L, "review-put-off-about")} }
                button { class: "mk-btn mk-btn-accent mk-review-again", onclick: event(move |_| again.set(true)), {t!(ws, L, "review-put-off-ask")} }
            } else if let Some(card) = asked {
                Ask { key: "{key.unwrap_or_default()}", handle, state, card, single, left: queue.len() }
            } else {
                h1 { {t!(ws, L, "review-nothing")} }
            }
        }
    }
}

#[component]
fn Ask(handle: DeskHandle, state: ReviewState, card: Card, single: bool, left: usize) -> Element {
    let ws = handle.ws;
    let mut last = state.last;
    let mut hints = use_signal(|| 0_usize);
    let mut shown = use_signal(|| false);
    let since = use_hook(|| {
        let _ = document::eval(&format!(
            "{CLOCK} c.sum = 0; c.since = document.hidden ? 0 : performance.now();"
        ));
        now_ms()
    });
    let desk = state.desk.read();
    let its = desk.states.get(&card.id);
    let open_now = its.is_some_and(|s| s.open > 0);
    let changed = is_changed(&card, its);
    let new = its.is_none_or(|s| s.begun.is_none());
    let item = card.item.clone();
    let long = matches!(item.ask.as_str(), "solve" | "prove");
    let text = {
        let card = card.clone();
        use_memo(move || {
            let asked = Asked {
                gap: card.gap,
                shown: shown(),
            };
            rebuild(&card.item.front, asked)
        })
    };
    let back = item.back.clone();
    let back = use_memo(move || rebuild(&back, Asked::default()));
    let link = address(&card.page.id, &[])
        .map(String::from)
        .unwrap_or_default();
    // before the solution of an open one, what it builds on
    let needs = if open_now {
        desk.library.required_by(&card.page.id)
    } else {
        vec![]
    };
    let due = if shown() {
        desk.due_after(&card)
    } else {
        [0; 4]
    };
    let busy = desk.busy;
    let total = item.hints.len();

    let given = {
        let card = card.clone();
        Callback::new(move |answer: Answer| {
            let card = card.clone();
            let mut asking = state.asking;
            let hints = *hints.peek();
            handle.run(async move {
                let clock = document::eval(&format!(
                    "{CLOCK} return Math.round(c.sum + (c.since ? performance.now() - c.since : 0));"
                ));
                let ms = clock.join::<u64>().await.unwrap_or(now_ms().saturating_sub(since));
                let id = card.id.clone();
                let event = handle.answer(card, answer, hints, ms).await?;
                let due = handle.desk.peek().states.get(&id).and_then(|s| s.due);
                let when = in_days(ws, due.unwrap_or_default());
                let said = match answer {
                    Answer::NotNow => t!(ws, L, "review-said-not-now"),
                    Answer::UnknownHidden => t!(ws, L, "review-said-hidden", when = when),
                    grade => format!("{}: {when}.", grade_name(ws, grade)),
                };
                last.set(Some(Last { event, said }));
                if single {
                    asking.set(Some(Asking::Today));
                }
                Ok(())
            });
        })
    };
    let hint = rsx! {
        if hints() < total {
            button { class: "mk-btn mk-review-hint", onclick: event(move |_| hints += 1), {t!(ws, L, "review-hint")} }
        }
    };
    let why = [
        new.then(|| t!(ws, L, "review-is-new")),
        open_now.then(|| t!(ws, L, "review-is-open")),
        changed.then(|| t!(ws, L, "review-is-changed")),
    ];
    let why: Vec<String> = why.into_iter().flatten().collect();

    rsx! {
        div { class: "mk-review-card", "data-card": "{card.id}", "data-shown": "{shown}",
            tabindex: "-1",
            onkeydown: event(move |e: KeyboardEvent| {
                if !e.modifiers().is_empty() || !shown() { return; }
                let Key::Character(c) = e.key() else { return };
                let Some(n) = c.parse::<usize>().ok().filter(|n| (1..=4).contains(n)) else { return };
                e.prevent_default();
                e.stop_propagation();
                given.call(Answer::GRADES[n - 1]);
            }),
            p { class: "mk-review-where",
                a { href: "{link}", target: "_blank", rel: "noopener noreferrer", "{card.page.title}" }
                if !single { span { class: "mk-muted", {t!(ws, L, "review-left", n = left)} } }
            }
            if long { h1 { "{item.title}" } }
            if !why.is_empty() { p { class: "mk-muted mk-review-why", {why.join(" · ")} } }
            article { lang: "{card.page.lang}",
                // rebuilt from an allow-list, never the published text itself (ADR-0033)
                div { class: "mk-review-text", dangerous_inner_html: "{text}" }
                for (i, source) in item.hints.iter().take(hints()).enumerate() {
                    div { key: "{i}",
                        h2 { {t!(ws, L, "review-hint")} }
                        div { class: "mk-review-text mk-review-hint-text", dangerous_inner_html: rebuild(source, Asked::default()) }
                    }
                }
                if shown() && !item.back.is_empty() {
                    div { class: "mk-review-text mk-review-back", dangerous_inner_html: "{back}" }
                }
            }
            if !needs.is_empty() && !shown() {
                aside {
                    h2 { {t!(ws, L, "review-needs")} }
                    ul {
                        for need in needs {
                            li { key: "{need.page}",
                                a { href: address(&need.page, &[]).map(String::from).unwrap_or_default(), target: "_blank", rel: "noopener noreferrer", "{need.title}" }
                            }
                        }
                    }
                }
            }
            if shown() {
                div { class: "mk-review-bar", role: "group", "aria-label": t!(ws, L, "review-how-well"),
                    for (i, grade) in Answer::GRADES.into_iter().enumerate() {
                        button { key: "{i}", class: "mk-btn mk-review-grade", "data-grade": grade.name(), disabled: busy, title: "{i + 1}",
                            onmounted: event(move |e: MountedEvent| async move { if i == 0 { let _ = e.set_focus(true).await; } }),
                            onclick: event(move |_| given.call(grade)),
                            {grade_name(ws, grade)}
                            small { {in_days(ws, due[i])} }
                        }
                    }
                }
            } else {
                div { class: "mk-review-bar",
                    // of an open one the hint is offered first
                    if open_now { {hint.clone()} }
                    button { class: "mk-btn mk-btn-accent mk-review-show",
                        onmounted: event(move |e: MountedEvent| async move { let _ = e.set_focus(true).await; }),
                        onclick: event(move |_| shown.set(true)),
                        match item.ask.as_str() {
                            "solve" => t!(ws, L, "review-show-solution"),
                            "prove" => t!(ws, L, "review-show-proof"),
                            _ => t!(ws, L, "review-show-answer"),
                        }
                    }
                    if !open_now { {hint} }
                    if item.hidden {
                        button { class: "mk-btn mk-review-hide", disabled: busy, onclick: event(move |_| given.call(Answer::UnknownHidden)), {t!(ws, L, "review-hide")} }
                    }
                    if !single {
                        button { class: "mk-btn mk-review-later", disabled: busy, onclick: event(move |_| given.call(Answer::NotNow)), {t!(ws, L, "review-later")} }
                    }
                }
            }
        }
    }
}

fn grade_name(ws: Workspace, grade: Answer) -> String {
    match grade {
        Answer::Again => t!(ws, L, "review-grade-again"),
        Answer::Hard => t!(ws, L, "review-grade-hard"),
        Answer::Good => t!(ws, L, "review-grade-good"),
        _ => t!(ws, L, "review-grade-easy"),
    }
}
