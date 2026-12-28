//! Rich (WYSIWYG) markdown mode: Milkdown's Crepe editor behind
//! [`RichTextBackend`]. Rust owns the markdown (`Document`); the view emits
//! whole-document changes, like the code editor did in Milestone 1.

use crate::{math, math_settings, L};
use dioxus::document::{self, Eval};
use dioxus::prelude::*;
use moonkale_ext_api::{t, Workspace};
use serde::{Deserialize, Serialize};

pub const BUNDLE: Asset = asset!("/assets/milkdown.js");
pub const BUNDLE_CSS: Asset = asset!("/assets/milkdown.css");
const CSS: Asset = asset!("/assets/rich.css");
/// KaTeX's stylesheet and woff2 fonts (spec 013): a folder asset so the
/// relative `fonts/…` urls inside `katex.min.css` keep working.
use moonkale_ext_api::media::math::KATEX_DIR;
/// Per-folder KaTeX macros, relative to the folder root.
pub const KATEX_FILE: &str = ".moonkale/katex.json";
/// The folder's Typst definitions for formulas, relative to the folder root.
pub const MATH_PREAMBLE_FILE: &str = ".moonkale/math.typ";

/// The replaceable contract (a Rust-native rich text view would implement it).
pub trait RichTextBackend {
    fn set_text(&self, markdown: &str);
    fn focus(&self);
    /// Which `[[targets]]` of the document resolve (spec 012).
    fn set_wiki_status(&self, spans: &[moonkale_ext_api::wiki::WikiSpan]);
    /// The answer to a `[[` completion request.
    fn wiki_candidates(&self, id: u32, items: &[moonkale_ext_api::wiki::WikiCandidate]);
    /// The answer to a formula the view asked about.
    fn math_result(&self, id: u32, answer: math::Answer);
    /// The math settings changed: ask about every formula again.
    fn math_redraw(&self);
}

pub enum RichEvent {
    Ready,
    Image {
        id: u32,
        path: String,
    },
    /// The view could not start (no host element, the bundle never
    /// loaded, Milkdown did not come up): the panel shows why and offers
    /// Retry instead of "Loading…" forever (Prompt26).
    Failed(String),
    Changed(String),
    /// A link was clicked (plain or Ctrl): follow it, creating the page if
    /// it does not exist.
    WikiLink(String),
    /// `[[query` typed: answer with `wiki_candidates(id, …)`.
    WikiQuery {
        id: u32,
        query: String,
    },
    /// A formula to draw: answer with `math_result`.
    Math(math::Request),
    /// A formula that stands in code: answer with what it holds.
    Unwrap {
        id: u32,
        code: String,
    },
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ToJs<'a> {
    Init {
        text: &'a str,
        /// KaTeX `\newcommand`s from `.moonkale/katex.json` (spec 013).
        /// (`rename_all` on the enum does not reach variant fields, P-077.)
        #[serde(rename = "katexMacros")]
        katex_macros: serde_json::Value,
        /// Shown with the source of a formula no Typst compiler was reached for.
        #[serde(rename = "mathNote")]
        math_note: String,
    },
    SetText {
        text: &'a str,
    },
    Image {
        id: u32,
        url: Option<String>,
    },
    Math {
        id: u32,
        #[serde(flatten)]
        answer: math::Answer,
    },
    MathRedraw,
    Focus,
    Destroy,
    WikiStatus {
        entries: Vec<WikiStatusEntry>,
    },
    WikiCandidates {
        id: u32,
        items: &'a [moonkale_ext_api::wiki::WikiCandidate],
    },
}

#[derive(Serialize)]
struct WikiStatusEntry {
    target: String,
    resolved: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum FromJs {
    Ready,
    Change {
        text: String,
    },
    Image {
        id: u32,
        path: String,
    },
    WikiLink {
        target: String,
    },
    WikiQuery {
        id: u32,
        query: String,
    },
    Math {
        id: u32,
        tex: String,
        display: bool,
        marker: Option<String>,
        #[serde(rename = "katexError")]
        katex_error: Option<String>,
    },
    Unwrap {
        id: u32,
        code: String,
    },
    Error {
        message: String,
    },
}

// Every wait is bounded (Prompt26: "sometimes stuck at Loading rich
// editor…"): the host element, the bundle — a head <script> of the first
// render can go missing (P-087), so it is inserted here if absent — and
// Milkdown's own start. A failure is reported, never swallowed.
const SCRIPT: &str = r#"
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const fail = async (message) => {
    dioxus.send({ kind: "error", message });
    for (;;) { const m = await dioxus.recv(); if (m.kind === "destroy") return; }
};
let el = null;
for (let i = 0; i < 50 && !(el = document.getElementById(ELEMENT_ID)); i++) await sleep(20);
if (!el) return fail("the editor's host element never appeared");
const ready = () => window.moonkale && window.moonkale.milkdown;
for (let i = 0; i < 15 && !ready(); i++) await sleep(20);
if (!ready()) {
    const src = new URL(BUNDLE_URL, document.baseURI || location.href).href;
    if (![...document.scripts].some((s) => s.src === src)) {
        const s = document.createElement("script");
        s.src = src;
        document.head.appendChild(s);
    }
    for (let i = 0; i < 1000 && !ready(); i++) await sleep(20);
    if (!ready()) return fail("the Milkdown bundle did not load (" + src + ")");
}
const md = window.moonkale.milkdown;
const init = await dioxus.recv();
try {
    const started = md.mount(el, init.text, (text) => dioxus.send({ kind: "change", text }), (target) => dioxus.send({ kind: "wikiLink", target }), { onImage: (id, path) => dioxus.send({kind: "image", id, path}), onMath: (id, tex, display, marker, katexError) => dioxus.send({kind: "math", id, tex, display, marker, katexError}), onUnwrap: (id, code) => dioxus.send({kind: "unwrap", id, code}), mathNote: init.mathNote, katexMacros: init.katexMacros || {}, onWikiQuery: (id, query) => dioxus.send({ kind: "wikiQuery", id, query }) });
    const timeout = sleep(20000).then(() => { throw new Error("Milkdown did not start within 20 s"); });
    await Promise.race([started, timeout]);
} catch (e) {
    return fail(String(e && e.message ? e.message : e));
}
dioxus.send({ kind: "ready" });
for (;;) {
    const msg = await dioxus.recv();
    if (msg.kind === "setText") md.setText(el, msg.text);
    else if (msg.kind === "wikiStatus") md.setWikiStatus(el, msg.entries);
    else if (msg.kind === "wikiCandidates") md.wikiCandidates(el, msg.id, msg.items);
    else if (msg.kind === "image") md.imageResult(el, msg.id, msg.url);
    else if (msg.kind === "math") md.mathResult(el, msg.id, msg);
    else if (msg.kind === "mathRedraw") md.mathRedraw(el);
    else if (msg.kind === "focus") md.focus(el);
    else if (msg.kind === "destroy") { md.destroy(el); break; }
}
"#;

pub struct MilkdownBackend {
    eval: Eval,
}

impl MilkdownBackend {
    pub fn mount(
        element_id: String,
        initial: String,
        katex_macros: serde_json::Value,
        math_note: String,
        on_event: Callback<RichEvent>,
    ) -> Self {
        let script = SCRIPT
            .replace("ELEMENT_ID", &serde_json::to_string(&element_id).unwrap())
            .replace(
                "BUNDLE_URL",
                &serde_json::to_string(&BUNDLE.to_string()).unwrap(),
            );
        let eval = document::eval(&script);
        let _ = eval.send(ToJs::Init {
            text: &initial,
            katex_macros,
            math_note,
        });
        let mut rx = eval;
        moonkale_ext_api::crash::spawn(async move {
            loop {
                match rx.recv::<FromJs>().await {
                    Ok(FromJs::Image { id, path }) => on_event.call(RichEvent::Image { id, path }),
                    Ok(FromJs::Ready) => on_event.call(RichEvent::Ready),
                    Ok(FromJs::Change { text }) => on_event.call(RichEvent::Changed(text)),
                    Ok(FromJs::WikiLink { target }) => on_event.call(RichEvent::WikiLink(target)),
                    Ok(FromJs::WikiQuery { id, query }) => {
                        on_event.call(RichEvent::WikiQuery { id, query })
                    }
                    Ok(FromJs::Math {
                        id,
                        tex,
                        display,
                        marker,
                        katex_error,
                    }) => on_event.call(RichEvent::Math(math::Request {
                        id,
                        tex,
                        display,
                        marker: math::language(marker.as_deref()),
                        katex_error,
                    })),
                    Ok(FromJs::Unwrap { id, code }) => {
                        on_event.call(RichEvent::Unwrap { id, code })
                    }
                    Ok(FromJs::Error { message }) => {
                        tracing::warn!("milkdown: {message}");
                        on_event.call(RichEvent::Failed(message));
                        break;
                    }
                    Err(dioxus::document::EvalError::Serialization(_)) => continue,
                    Err(_) => break,
                }
            }
        });
        Self { eval }
    }
}

impl RichTextBackend for MilkdownBackend {
    fn set_text(&self, markdown: &str) {
        let _ = self.eval.send(ToJs::SetText { text: markdown });
    }
    fn focus(&self) {
        let _ = self.eval.send(ToJs::Focus);
    }
    fn set_wiki_status(&self, spans: &[moonkale_ext_api::wiki::WikiSpan]) {
        let entries = spans
            .iter()
            .map(|s| WikiStatusEntry {
                target: s.target.clone(),
                resolved: s.resolved,
            })
            .collect();
        let _ = self.eval.send(ToJs::WikiStatus { entries });
    }
    fn wiki_candidates(&self, id: u32, items: &[moonkale_ext_api::wiki::WikiCandidate]) {
        let _ = self.eval.send(ToJs::WikiCandidates { id, items });
    }
    fn math_result(&self, id: u32, answer: math::Answer) {
        let _ = self.eval.send(ToJs::Math { id, answer });
    }
    fn math_redraw(&self) {
        let _ = self.eval.send(ToJs::MathRedraw);
    }
}

impl Drop for MilkdownBackend {
    fn drop(&mut self) {
        let _ = self.eval.send(ToJs::Destroy);
    }
}

/// The rich view of one markdown document.
#[component]
pub fn RichPanel(ws: Workspace, node: moonkale_core::NodeId) -> Element {
    let Some(mut doc) = ws.document(node) else {
        return rsx! { div { class: "mk-editor-missing", "Document is not open." } };
    };
    let element_id = moonkale_ext_api::links::panel_element_id("mk-rich", node);
    let mut backend: Signal<Option<std::rc::Rc<MilkdownBackend>>> = use_signal(|| None);
    let mut ready = use_signal(|| false);
    let mut error: Signal<Option<String>> = use_signal(|| None);
    let mut props_open = use_signal(|| false);
    // Bumped on ready and on every change; the effect below re-checks which
    // links resolve (debounced) and pushes the status into the view.
    let mut wiki_epoch = use_signal(|| 0u64);
    {
        moonkale_ext_api::crash::use_effect(move || {
            let epoch = wiki_epoch();
            let _ = ws.sources.graph_epoch.read();
            if epoch == 0 {
                return;
            }
            moonkale_ext_api::crash::spawn(async move {
                futures_timer::Delay::new(std::time::Duration::from_millis(300)).await;
                if *wiki_epoch.peek() != epoch {
                    return; // superseded by a newer change
                }
                let (from, text) = {
                    let d = doc.peek();
                    (d.node.clone(), d.text.clone())
                };
                let spans = ws.wiki_spans(&from, &text).await;
                if let Some(b) = backend.peek().as_ref() {
                    b.set_wiki_status(&spans);
                }
            });
        });
    }

    // The body the view shows. It starts at the one the view is mounted with:
    // pushing that again on Ready made the view adopt the raw text as its
    // baseline, and its normalised serialisation then counted as an edit
    // (P-165).
    let mut last_seen = use_signal(|| split_frontmatter(&doc.peek().text).1.to_string());
    // The body holds math the view cannot write back: its edits are not taken.
    let locked = use_signal(|| false);
    // Formulas waiting for an answer; one compile request is in flight at a
    // time, holding every formula that arrived meanwhile (up to its caps).
    let mut formulas: Signal<Vec<math::Request>> = use_signal(Vec::new);
    let mut compiling = use_signal(|| false);
    let mut preamble: Signal<String> = use_signal(String::new);
    // What `.moonkale/markdown.json` says, and with it the settings and the
    // front matter: which renderer the formulas try (WP-36).
    let mut folder_math: Signal<moonkale_ext_api::MathFile> = use_signal(Default::default);
    let preference = use_memo(move || {
        let page = {
            let d = doc.read();
            let (front, _) = split_frontmatter(&d.text);
            math_settings::front_matter(frontmatter_yaml(front))
        };
        math_settings::preference([
            &ws.settings.resolved.read().math,
            &folder_math.read(),
            &page,
        ])
    });
    let answer_formulas = use_callback(move |()| {
        if *compiling.peek() {
            return;
        }
        compiling.set(true);
        moonkale_ext_api::crash::spawn(async move {
            loop {
                // Collect what the view asks in one go.
                futures_timer::Delay::new(std::time::Duration::from_millis(20)).await;
                let mounted = backend.peek().clone();
                let batch = math::take_batch(&mut formulas.write(), *preference.peek());
                if batch.is_empty() {
                    break;
                }
                let sources = math::typst_sources(&batch);
                let compiled = match ws.compile_math() {
                    _ if sources.is_empty() => Some(Vec::new()),
                    Some(compile) => {
                        let preamble = preamble.peek().clone();
                        match compile(sources, preamble).await {
                            Ok(results) => Some(results),
                            Err(e) => {
                                tracing::warn!("formulas: {e}");
                                None
                            }
                        }
                    }
                    None => None,
                };
                let answers = math::answers(batch, compiled);
                // A view that was replaced meanwhile asks again itself.
                if let (Some(mounted), Some(current)) = (mounted, backend.peek().as_ref()) {
                    if std::rc::Rc::ptr_eq(&mounted, current) {
                        for (id, answer) in answers {
                            current.math_result(id, answer);
                        }
                    }
                }
            }
            compiling.set(false);
        });
    });

    // Why the view could not start; shown with Retry in place of "Loading…".
    let mut failed: Signal<Option<String>> = use_signal(|| None);
    // A callback, not a closure: `onmounted` starts the view and Retry starts
    // it again.
    let mount = use_callback({
        let element_id = element_id.clone();
        move |()| {
            if backend.peek().is_some() {
                return;
            }
            // The view shows the body only; the YAML front matter stays in
            // Rust and is edited in the Properties bar (spec 019).
            let initial = {
                let full = doc.peek().text.clone();
                let body = split_frontmatter(&full).1;
                last_seen.set(body.to_string());
                for_view(body, locked)
            };
            let on_event = Callback::new(move |ev: RichEvent| match ev {
                RichEvent::Image { id, path } => {
                    let from = doc.peek().node.clone();
                    let mounted = backend.peek().clone();
                    moonkale_ext_api::crash::spawn(async move {
                        let url = moonkale_code_view::source_image_url(ws, &from, &path).await;
                        if let (Some(mounted), Some(current)) = (mounted, backend.peek().as_ref()) {
                            if std::rc::Rc::ptr_eq(&mounted, current) {
                                let _ = current.eval.send(ToJs::Image { id, url });
                            }
                        }
                    });
                }
                RichEvent::Ready => {
                    ready.set(true);
                    wiki_epoch += 1;
                }
                RichEvent::Failed(why) => {
                    failed.set(Some(why));
                }
                RichEvent::Changed(view) => {
                    if *locked.peek() {
                        return;
                    }
                    let body = moonkale_math::restore(&view);
                    last_seen.set(body.clone());
                    doc.with_mut(|d| {
                        let (fm, _) = split_frontmatter(&d.text);
                        d.text = format!("{fm}{body}");
                    });
                    wiki_epoch += 1;
                }
                RichEvent::WikiLink(target) => {
                    let from = doc.peek().node.clone();
                    moonkale_ext_api::crash::spawn(async move {
                        let _ = ws.follow_wiki(&from, &target, true).await;
                    });
                }
                RichEvent::Math(request) => {
                    formulas.write().push(request);
                    answer_formulas.call(());
                }
                RichEvent::Unwrap { id, code } => {
                    if let Some(b) = backend.peek().as_ref() {
                        b.math_result(id, math::unwrap(&code));
                    }
                }
                RichEvent::WikiQuery { id, query } => {
                    moonkale_ext_api::crash::spawn(async move {
                        let items = ws.wiki_candidates(&query, 12).await;
                        if let Some(b) = backend.peek().as_ref() {
                            b.wiki_candidates(id, &items);
                        }
                    });
                }
            });
            let element_id = element_id.clone();
            let source = doc.peek().node.source.clone();
            moonkale_ext_api::crash::spawn(async move {
                let macros = katex_macros(ws, &source).await;
                preamble.set(math_preamble(ws, &source).await);
                folder_math.set(folder_settings(ws, &source).await);
                formulas.write().clear();
                let note = t!(ws, L, "md-math-no-typst");
                backend.set(Some(std::rc::Rc::new(MilkdownBackend::mount(
                    element_id, initial, macros, note, on_event,
                ))));
            });
        }
    });

    // A save, or a change on disk, may have been `.moonkale/markdown.json`.
    {
        moonkale_ext_api::crash::use_effect(move || {
            let _ = ws.sources.graph_epoch.read();
            let _ = ws.sources.fs_epoch.read();
            if !ready() {
                return;
            }
            let source = doc.peek().node.source.clone();
            moonkale_ext_api::crash::spawn(async move {
                let read = folder_settings(ws, &source).await;
                if *folder_math.peek() != read {
                    folder_math.set(read);
                }
            });
        });
    }
    // A changed preference draws the formulas of the open view again.
    {
        let mut drawn_with = use_signal(|| None);
        moonkale_ext_api::crash::use_effect(move || {
            let now = preference();
            if !ready() {
                return;
            }
            let before = drawn_with.replace(Some(now));
            if before.is_some_and(|before| before != now) {
                if let Some(b) = backend.peek().as_ref() {
                    b.math_redraw();
                }
            }
        });
    }

    // Text replaced from outside (reload / revert): push it into the view.
    {
        moonkale_ext_api::crash::use_effect(move || {
            let (text, version) = {
                let d = doc.read();
                (d.text.clone(), d.version)
            };
            let _ = version;
            if !ready() {
                return;
            }
            // Only when the body jumped (not our own keystrokes, not a
            // front-matter edit): the view already has what it emitted.
            let (_, body) = split_frontmatter(&text);
            if *last_seen.peek() == body {
                return;
            }
            last_seen.set(body.to_string());
            if let Some(b) = backend.peek().as_ref() {
                b.set_text(&for_view(body, locked));
            }
        });
    }

    let typography = {
        let s = ws.settings.resolved.read();
        let mut css = format!("--mk-rich-size: {}px;", s.editor.rich_font_size);
        if let Some(f) = font_family(&s.editor.rich_font) {
            css.push_str(&format!(" --mk-rich-font: {f};"));
        }
        if let Some(f) = font_family(&s.editor.rich_code_font) {
            css.push_str(&format!(" --mk-rich-code-font: {f};"));
        }
        css
    };
    let dirty = doc.read().dirty();
    let save = move |_: ()| {
        moonkale_ext_api::crash::spawn(async move {
            if let Err(e) = ws.save(node).await {
                error.set(Some(e.to_string()));
            } else {
                error.set(None);
            }
        });
    };
    let reload = move |_| {
        moonkale_ext_api::crash::spawn(async move {
            let _ = ws.reload(node).await;
        });
    };

    rsx! {
        moonkale_ext_api::Stylesheet { href: BUNDLE_CSS }
        moonkale_ext_api::StylesheetUrl { href: format!("{KATEX_DIR}/katex.min.css") }
        moonkale_ext_api::Stylesheet { href: CSS }
        document::Script { src: BUNDLE, defer: true }
        div {
            class: "mk-rich",
            onkeydown: moonkale_ext_api::crash::event(move |e: dioxus::prelude::KeyboardEvent| {
                if moonkale_ext_api::keys::primary(&e.modifiers()) && e.key() == Key::Character("s".into()) {
                    e.prevent_default();
                    e.stop_propagation(); // the frame would dispatch Save again
                    save(());
                }
            }),
            div { class: "mk-editor-toolbar",
                span { class: "mk-editor-path", "{doc.read().node.native_key}" }
                if dirty { span { class: "mk-editor-dirty", title: t!(ws, L, "unsaved-changes"), "●" } }
                span { class: "mk-editor-spacer" }
                span { class: "mk-editor-meta", {t!(ws, L, "md-rich-meta")} }
                moonkale_ext_api::icons::ToolbarActions {
                    primary: rsx! { moonkale_ext_api::icons::IconButton {
                    icon: "save",
                    label: t!(ws, L, "save"),
                    command: "file.save".to_string(),
                    disabled: !dirty,
                    onclick: moonkale_ext_api::crash::event(move |_| save(())),
                } },

                moonkale_ext_api::icons::IconButton {
                    icon: "reload",
                    label: t!(ws, L, "reload"),
                    description: t!(ws, L, "reload-title"),
                    onclick: moonkale_ext_api::crash::event(reload),
                }
                moonkale_ext_api::icons::PanelSettingsButton {}

                }
            }
            if let Some(e) = error() {
                div { class: "mk-editor-error", "{e}" }
            }
            // Front matter as a Properties bar: a one-line summary, click to
            // edit the YAML itself (spec 019).
            {
                let text = doc.read().text.clone();
                let (fm, _) = split_frontmatter(&text);
                let yaml = frontmatter_yaml(fm).to_string();
                let summary = frontmatter_summary(&yaml);
                let has = !fm.is_empty();
                rsx! {
                    div { class: if props_open() { "mk-props mk-props-open" } else { "mk-props" },
                        button { class: "mk-props-head", r#type: "button", title: if has { "Front matter (YAML) — click to edit" } else { "Add front matter" },
                            onclick: moonkale_ext_api::crash::event(move |_| props_open.toggle()),
                            span { class: "mk-props-caret", if props_open() { "▾" } else { "▸" } }
                            span { class: "mk-props-label", {t!(ws, L, "md-properties")} }
                            span { class: "mk-props-summary", if has { "{summary}" } else { {t!(ws, L, "md-properties-none")} } }
                        }
                        if props_open() {
                            textarea { class: "mk-props-yaml", rows: "{yaml.lines().count().max(2) + 1}", spellcheck: "false",
                                placeholder: "title: …\ntags: [a, b]",
                                value: "{yaml}",
                                oninput: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                                    let v = e.value();
                                    doc.with_mut(|d| {
                                        let (_, body) = split_frontmatter(&d.text);
                                        let body = body.to_string();
                                        d.text = join_frontmatter(&v, &body);
                                    });
                                }),
                            }
                        }
                    }
                }
            }
            if locked() {
                div { class: "mk-editor-error mk-rich-locked", role: "alert", {t!(ws, L, "md-rich-locked")} }
            }
            if let Some(why) = failed() {
                div { class: "mk-rich-loading mk-rich-failed", role: "alert",
                    span { {t!(ws, L, "md-rich-failed", error = why.to_string())} }
                    button { class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| {
                        failed.set(None);
                        backend.set(None); // dropping it tells the old script to stop
                        mount.call(());
                    }), {t!(ws, L, "retry")} }
                }
            } else if !ready() {
                div { class: "mk-rich-loading", "Loading rich editor…" }
            }
            // Typography from the settings (Prompt23): CSS variables the
            // stylesheet applies to the ProseMirror content and code blocks.
            div { id: "{element_id}", class: "mk-rich-host", style: "{typography}", onmounted: moonkale_ext_api::crash::event(move |_| mount.call(()) )}
        }
    }
}

/// The body as the view gets it: the formulas it would rewrite are put into
/// code (`moonkale_math::protect`, P-249). `locked` is set when that cannot be
/// undone exactly.
fn for_view(body: &str, mut locked: Signal<bool>) -> String {
    let protected = moonkale_math::protect(body);
    if *locked.peek() == protected.faithful {
        locked.set(!protected.faithful);
    }
    protected.text
}

/// KaTeX macros for a folder: `.moonkale/katex.json` →
/// `{ "macros": { "\\R": "\\mathbb{R}" } }` (spec 013); `{}` when absent
/// or malformed (the status bar says so).
async fn katex_macros(mut ws: Workspace, source: &moonkale_core::SourceId) -> serde_json::Value {
    let Some(text) = ws.read_text_at(source, KATEX_FILE).await else {
        return serde_json::json!({});
    };
    match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(v) => v
            .get("macros")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({})),
        Err(e) => {
            ws.set_status(t!(
                ws,
                L,
                "md-katex-ignored",
                file = KATEX_FILE,
                error = e.to_string()
            ));
            serde_json::json!({})
        }
    }
}

/// The folder's `.moonkale/math.typ` for formulas; empty when absent or over
/// the bound (the status bar says so).
async fn math_preamble(mut ws: Workspace, source: &moonkale_core::SourceId) -> String {
    const MAX: usize = 16 * 1024;
    let text = ws
        .read_text_at(source, MATH_PREAMBLE_FILE)
        .await
        .unwrap_or_default();
    if text.len() > MAX {
        ws.set_status(t!(
            ws,
            L,
            "md-math-preamble-large",
            file = MATH_PREAMBLE_FILE
        ));
        return String::new();
    }
    text
}

/// The `math` object of the folder's `.moonkale/markdown.json`; nothing when
/// it is absent or unreadable (the status bar says so).
async fn folder_settings(
    mut ws: Workspace,
    source: &moonkale_core::SourceId,
) -> moonkale_ext_api::MathFile {
    let file = math_settings::MARKDOWN_FILE;
    let Some(text) = ws.read_text_at(source, file).await else {
        return Default::default();
    };
    math_settings::folder(&text).unwrap_or_else(|error| {
        ws.set_status(t!(ws, L, "md-settings-ignored", file = file, error = error));
        Default::default()
    })
}

/// A font setting as a CSS `font-family` list, or `None` (#19: the value
/// went into a style string as is, so `url(…)` or a `;` passed): names
/// (quoted or not) of letters, digits, spaces, `-` and `_`, comma-separated.
fn font_family(setting: &str) -> Option<String> {
    let s = setting.trim();
    if s.is_empty() || s.len() > 200 {
        return None;
    }
    let ok = s.split(',').all(|name| {
        let n = name.trim();
        let bare = n
            .strip_prefix('"')
            .and_then(|n| n.strip_suffix('"'))
            .or_else(|| n.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')))
            .unwrap_or(n);
        !bare.is_empty()
            && bare
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    });
    ok.then(|| s.to_string())
}

/// Split leading YAML front matter (`---\n…\n---\n`) from the body. The
/// first part keeps its delimiters and trailing newline so the two halves
/// concatenate back to the original text.
pub fn split_frontmatter(text: &str) -> (&str, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return ("", text);
    };
    let mut offset = text.len() - rest.len();
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end() == "---" {
            // Only YAML is front matter (#19): a note may start with a
            // thematic break, and the text up to the next one is content.
            let inner = &text[text.len() - rest.len()..offset - line.len()];
            return if looks_like_yaml(inner) {
                (&text[..offset], &text[offset..])
            } else {
                ("", text)
            };
        }
    }
    ("", text)
}

/// Every line a `key: value`, a `- item`, an indented continuation, a
/// comment, or blank; and it does not start with a blank line.
fn looks_like_yaml(block: &str) -> bool {
    if block.starts_with(['\n', '\r']) {
        return false;
    }
    block.lines().all(|l| {
        let t = l.trim_end();
        t.is_empty()
            || t.starts_with([' ', '\t', '#'])
            || t.starts_with("- ")
            || t == "-"
            || t.split_once(':').is_some_and(|(k, _)| {
                !k.is_empty()
                    && k.chars().all(|c| {
                        c.is_alphanumeric() || matches!(c, '_' | '-' | ' ' | '.' | '"' | '\'')
                    })
            })
    })
}

/// The YAML between the delimiters of a front-matter block ("" when none).
pub fn frontmatter_yaml(fm: &str) -> &str {
    let inner = fm
        .strip_prefix("---\n")
        .or_else(|| fm.strip_prefix("---\r\n"))
        .unwrap_or("");
    let inner = inner.trim_end_matches('\n').trim_end_matches('\r');
    inner
        .strip_suffix("---")
        .map(|s| s.trim_end_matches(['\n', '\r']))
        .unwrap_or("")
}

/// Front matter from YAML + body; empty YAML removes the block.
pub fn join_frontmatter(yaml: &str, body: &str) -> String {
    if yaml.trim().is_empty() {
        return body.to_string();
    }
    format!("---\n{}\n---\n{body}", yaml.trim_end_matches('\n'))
}

/// `title: "X" · tags: [a, b] · …` for the collapsed bar (first three keys).
fn frontmatter_summary(yaml: &str) -> String {
    let parts: Vec<String> = yaml
        .lines()
        .filter(|l| !l.starts_with(' ') && l.contains(':'))
        .take(3)
        .map(|l| {
            let (k, v) = l.split_once(':').unwrap_or((l, ""));
            let v = v.trim().trim_matches('"');
            let v: String = if v.chars().count() > 40 {
                format!("{}…", v.chars().take(40).collect::<String>())
            } else {
                v.to_string()
            };
            if v.is_empty() {
                k.trim().to_string()
            } else {
                format!("{}: {v}", k.trim())
            }
        })
        .collect();
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_settings_are_font_names_only() {
        assert_eq!(
            font_family(" \"Source Serif 4\", Georgia, serif ").as_deref(),
            Some("\"Source Serif 4\", Georgia, serif")
        );
        assert_eq!(
            font_family("JetBrains Mono, monospace").as_deref(),
            Some("JetBrains Mono, monospace")
        );
        assert_eq!(font_family("x; background: url(https://evil/)"), None);
        assert_eq!(font_family("url(x)"), None);
        assert_eq!(font_family(""), None);
    }

    #[test]
    fn frontmatter_round_trips() {
        let text = "---\ntitle: \"A\"\ntags: [x]\n---\n# A\n\nbody\n";
        let (fm, body) = split_frontmatter(text);
        assert_eq!(fm, "---\ntitle: \"A\"\ntags: [x]\n---\n");
        assert_eq!(body, "# A\n\nbody\n");
        assert_eq!(format!("{fm}{body}"), text);
        assert_eq!(frontmatter_yaml(fm), "title: \"A\"\ntags: [x]");
        assert_eq!(join_frontmatter(frontmatter_yaml(fm), body), text);
        assert_eq!(join_frontmatter("", body), body);
        assert_eq!(
            split_frontmatter("no front matter\n---\n"),
            ("", "no front matter\n---\n")
        );
        // #19: a thematic break first, prose up to the next one: content.
        let ruled = "---\n\nSome text.\n\n---\nmore\n";
        assert_eq!(split_frontmatter(ruled), ("", ruled));
        let prose = "---\nThis is just a sentence.\n---\n";
        assert_eq!(split_frontmatter(prose), ("", prose));
        let listy = "---\ntags:\n  - a\n  - b\n# comment\n---\nbody";
        assert_eq!(split_frontmatter(listy).1, "body");
        assert_eq!(
            frontmatter_summary("title: \"A\"\ntags: [x]\ndescription: long\nmore: 1"),
            "title: A · tags: [x] · description: long"
        );
    }
}
