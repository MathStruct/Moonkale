//! The panel at the side: today, the open cards, what was chosen, and the history's file.

use crate::desk::{now, DeskHandle};
use crate::{Asking, ReviewState, CSS, L};
use dioxus::prelude::*;
use moonkale_ext_api::crash::event;
use moonkale_ext_api::{t, Workspace};
use moonkale_learning::dates::Day;
use moonkale_learning::events::MAX_FILE;
use moonkale_learning::items::{Collection, Required};
use moonkale_learning::queue::{open, Why};

/// "tomorrow", "in 5 days".
pub fn in_days(ws: Workspace, day: Day) -> String {
    match day - now().1 {
        ..=0 => t!(ws, L, "review-in-0"),
        n => t!(ws, L, "review-in", n = n),
    }
}

#[component]
pub fn SidePanel(ws: Workspace, state: ReviewState) -> Element {
    let handle = state.use_desk(ws);
    let choosing = use_signal(|| false);
    let desk = state.desk.read();
    let queue = desk.queue();
    let count = |why| queue.iter().filter(|a| a.why == why && !a.put_off).count();
    let (due, opened, new) = (count(Why::Due), count(Why::Open), count(Why::New));
    let put_off = queue.iter().filter(|a| a.put_off).count();
    let still_open = open(&desk.cards, &desk.states);
    let next = desk
        .cards
        .iter()
        .filter_map(|c| desk.states.get(&c.id)?.due)
        .filter(|d| *d > now().1)
        .min();
    let (busy, any) = (desk.busy, !desk.cards.is_empty());

    rsx! {
        moonkale_ext_api::Stylesheet { href: CSS }
        div { class: "mk-review-side", "data-busy": "{busy}", "data-loaded": "{desk.loaded}",
            if !desk.said.is_empty() {
                p { class: "mk-review-said", role: "status", "{desk.said}" }
            }
            if any {
                section {
                    h2 { {t!(ws, L, "review-today")} }
                    if queue.is_empty() {
                        p { class: "mk-review-done", {t!(ws, L, "review-nothing")} }
                        if let Some(next) = next {
                            p { class: "mk-muted", {t!(ws, L, "review-next", when = in_days(ws, next))} }
                        }
                    } else {
                        p { class: "mk-review-counts",
                            span { {t!(ws, L, "review-due", n = due)} }
                            if opened > 0 { span { {t!(ws, L, "review-open-due", n = opened)} } }
                            span { {t!(ws, L, "review-new", n = new)} }
                            if put_off > 0 { span { {t!(ws, L, "review-put-off", n = put_off)} } }
                        }
                        button { class: "mk-btn mk-review-start", onclick: event(move |_| state.ask(ws, Asking::Today)),
                            {t!(ws, L, "review-start")} }
                    }
                }
            }
            if !still_open.is_empty() {
                section { class: "mk-review-open",
                    h2 { {t!(ws, L, "review-open")} }
                    ul {
                        for i in still_open {
                            {
                                let card = &desk.cards[i];
                                let id = card.id.clone();
                                let due = desk.states.get(&card.id).and_then(|s| s.due).unwrap_or_default();
                                rsx! { li { key: "{card.id}",
                                    button { class: "mk-review-row", onclick: event(move |_| state.ask(ws, Asking::One(id.clone()))),
                                        span { "{card.item.title}" }
                                        small { class: "mk-muted", "{card.page.title} · {in_days(ws, due)}" }
                                    }
                                } }
                            }
                        }
                    }
                }
            }
            Chosen { ws, state, choosing }
            if any || !desk.events.is_empty() {
                History { handle }
            }
        }
    }
}

/// The collections; all of them while the learner is choosing.
#[component]
fn Chosen(ws: Workspace, state: ReviewState, choosing: Signal<bool>) -> Element {
    let handle = state.handle(ws);
    let desk = state.desk.read();
    let mut choosing = choosing;
    let mut wanted = use_signal(String::new);
    let chosen = desk.chosen().to_vec();
    let busy = desk.busy;
    let none = chosen.is_empty();
    let per_day = desk.new_per_day();
    let mine: Vec<Collection> = desk
        .library
        .sites
        .iter()
        .flat_map(|s| s.collections())
        .filter(|c| chosen.contains(&c.id))
        .collect();
    // chosen, and not to be had
    let gone: Vec<Collection> = chosen
        .iter()
        .filter(|id| desk.loaded && !mine.iter().any(|c| c.id == **id))
        .map(|id| Collection {
            id: id.clone(),
            title: id.rsplit('/').next().unwrap_or(id).to_string(),
            description: String::new(),
            count: 0,
        })
        .collect();
    rsx! {
        section { class: "mk-review-chosen",
            h2 { {t!(ws, L, "review-collections")} }
            if none && desk.loaded { p { class: "mk-muted", {t!(ws, L, "review-welcome")} } }
            ul {
                for c in mine.into_iter().chain(gone) {
                    {
                        let missing = desk.library.missing_for(&c.id, &desk.cards);
                        rsx! { Row { key: "{c.id}", handle, collection: c, chosen: true, busy, missing } }
                    }
                }
            }
            if choosing() {
                if let Some(sites) = &desk.offers {
                    input { r#type: "search", class: "mk-review-search", value: "{wanted}",
                        aria_label: t!(ws, L, "review-search"), placeholder: t!(ws, L, "review-search"),
                        oninput: event(move |e: FormEvent| wanted.set(e.value())) }
                    for site in sites {
                        {
                            let search = wanted.read().to_lowercase();
                            let found: Vec<_> = site.collections().into_iter()
                                .filter(|c| !chosen.contains(&c.id) && c.title.to_lowercase().contains(&search))
                                .collect();
                            rsx! {
                                if !found.is_empty() {
                                    h3 { key: "{site.list.site}", "{site.list.title}" }
                                    ul { class: "mk-review-offers",
                                        for c in found { Row { key: "{c.id}", handle, collection: c, chosen: false, busy, missing: vec![] } }
                                    }
                                }
                            }
                        }
                    }
                } else if busy {
                    p { class: "mk-muted", {t!(ws, L, "review-loading")} }
                }
            }
            button { class: "mk-btn mk-review-choose", "aria-expanded": "{choosing}", disabled: !desk.loaded || (busy && !choosing()), onclick: event(move |_| {
                    let open = !choosing();
                    choosing.set(open);
                    if open && state.desk.peek().offers.is_none() { handle.run(handle.browse()); }
                }),
                if choosing() { {t!(ws, L, "review-choose-done")} } else { {t!(ws, L, "review-choose")} }
            }
            if !none {
                label { class: "mk-review-number",
                    {t!(ws, L, "review-new-per-day")}
                    input { r#type: "number", min: "0", max: "1000", value: "{per_day}", onchange: event(move |e: FormEvent| {
                        if let Ok(n) = e.value().parse() { handle.run(handle.set_new_per_day(n)); }
                    }) }
                }
            }
        }
    }
}

#[component]
fn Row(
    handle: DeskHandle,
    collection: Collection,
    chosen: bool,
    busy: bool,
    missing: Vec<Required>,
) -> Element {
    let ws = handle.ws;
    let id = collection.id.clone();
    let label = if chosen {
        t!(ws, L, "review-remove", title = collection.title.clone())
    } else {
        t!(ws, L, "review-add", title = collection.title.clone())
    };
    let all: Vec<String> = missing.iter().map(|m| m.page.clone()).collect();
    let names: Vec<_> = missing.iter().map(|m| m.title.as_str()).collect();
    rsx! {
        li { "data-collection": "{collection.id}",
            div { class: "mk-review-collection",
                span { "{collection.title}" }
                if collection.count > 0 { small { class: "mk-muted", "{collection.count}" } }
                button { class: "mk-btn mk-btn-mini", title: "{label}", "aria-label": "{label}", disabled: busy,
                    onclick: event(move |_| handle.run(handle.choose(id.clone(), !chosen))),
                    if chosen { "−" } else { "+" } }
            }
            if !collection.description.is_empty() { p { class: "mk-muted", "{collection.description}" } }
            if !missing.is_empty() {
                p { class: "mk-review-missing",
                    {t!(ws, L, "review-builds-on", names = names.join(", "))}
                    " "
                    button { class: "mk-btn mk-btn-mini", disabled: busy, onclick: event(move |_| {
                        let all = all.clone();
                        handle.run(async move {
                            for page in all { handle.choose(page, true).await?; }
                            Ok(())
                        });
                    }), {t!(ws, L, "review-add-too")} }
                }
            }
        }
    }
}

/// The history as a file, to and from the learning app.
#[component]
fn History(handle: DeskHandle) -> Element {
    let ws = handle.ws;
    let n = handle.desk.read().events.len();
    let importing = move |e: FormEvent| {
        let files = e.files();
        handle.run(async move {
            let Some(file) = files.first() else {
                return Ok(());
            };
            let failed = |e: String| t!(ws, L, "review-import-failed", error = e);
            if file.size() > MAX_FILE as u64 {
                return Err(failed("> 64 MiB".into()));
            }
            let bytes = file.read_bytes().await.map_err(|e| failed(e.to_string()))?;
            let text = String::from_utf8(bytes.to_vec()).map_err(|e| failed(e.to_string()))?;
            handle.import(text).await
        });
    };
    rsx! {
        section { class: "mk-review-history",
            h2 { {t!(ws, L, "review-history")} }
            p { class: "mk-muted", {t!(ws, L, "review-history-about", n = n)} }
            button { class: "mk-btn mk-review-export", disabled: n == 0, onclick: event(move |_| {
                    // written as a JSON string, so that no text of an event is read as script
                    let text = serde_json::to_string(&handle.export()).unwrap_or_default().replace('<', "\\u003c");
                    let _ = document::eval(&format!("const url=URL.createObjectURL(new Blob([{text}],{{type:'application/jsonl'}})); const a=document.createElement('a'); a.href=url; a.download='learning.events.jsonl'; a.click(); setTimeout(()=>URL.revokeObjectURL(url),1000);"));
                }), {t!(ws, L, "review-export")} }
            label { class: "mk-btn mk-review-import",
                {t!(ws, L, "review-import")}
                input { r#type: "file", accept: ".jsonl", onchange: event(importing) }
            }
        }
    }
}
