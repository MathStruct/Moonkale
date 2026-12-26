//! The panel: a tab strip of sessions and one Dioxus-rendered screen per
//! session. No JavaScript of ours: the screen is `vt100`, sizes come from
//! Dioxus's `MountedData::get_client_rect`, keys from `onkeydown`.

use crate::keys::encode;
use crate::L;
use dioxus::html::geometry::WheelDelta;
use dioxus::prelude::*;
use moonkale_ext_api::prelude::*;
use moonkale_ext_api::t;
use moonkale_live::LiveRuns;
use moonkale_terminal::{links, Session, SessionId, TerminalBackend};
use std::cell::RefCell;
use std::rc::Rc;

pub const PANEL_ID: &str = "terminal-native";
const CSS: Asset = asset!("/assets/terminal-native.css");
const SCROLLBACK: usize = 5_000;

/// A session with its screen.
pub struct NativeSession {
    pub id: SessionId,
    pub title: String,
    pub backend: Box<dyn TerminalBackend>,
    pub parser: vt100::Parser,
    pub relay: moonkale_terminal::Relay,
    /// Bumped per output chunk: the view re-renders.
    pub frame: Signal<u64>,
}

/// Sessions compare by id (a prop of `SessionView`).
impl PartialEq for NativeSession {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
    }
}

impl NativeSession {
    pub fn new(session: Session) -> Self {
        let Session {
            id, title, backend, ..
        } = session;
        Self {
            id,
            title,
            backend,
            parser: vt100::Parser::new(24, 80, SCROLLBACK),
            relay: moonkale_terminal::Relay::new(),
            frame: Signal::new_in_scope(0, ScopeId::ROOT),
        }
    }

    /// Share the session and pump its output into the screen for as long
    /// as the session lives — not for as long as a view of it is mounted
    /// (#12: docking the panel elsewhere ended the output for good). The
    /// pump holds the session weakly, so closing it still drops the backend,
    /// which ends the stream.
    /// `runs` finds running models in what the session shows (WP-38).
    pub fn start(self, runs: &LiveRuns) -> Rc<RefCell<NativeSession>> {
        let session = Rc::new(RefCell::new(self));
        let output = session.borrow_mut().backend.take_output();
        if let Some(mut output) = output {
            let weak = Rc::downgrade(&session);
            let mut tap = runs.tap_of(session.borrow().id.0);
            moonkale_ext_api::crash::spawn_forever(async move {
                use futures_util::StreamExt;
                let mut feed = |bytes: &[u8]| {
                    let Some(s) = weak.upgrade() else {
                        return false;
                    };
                    let mut s = s.borrow_mut();
                    let private = s.backend.private_input();
                    s.relay.set_private(private);
                    if !private {
                        tap.feed(bytes);
                    }
                    s.relay.push(bytes);
                    s.parser.process(bytes);
                    let mut f = s.frame;
                    drop(s);
                    f += 1;
                    true
                };
                while let Some(chunk) = output.next().await {
                    if !feed(&chunk) {
                        return;
                    }
                }
                feed(b"\r\n[process ended]\r\n");
            });
        }
        let weak = Rc::downgrade(&session);
        moonkale_ext_api::crash::spawn_forever(async move {
            let mut previous = false;
            loop {
                crate::sleep_ms(100).await;
                let Some(session) = weak.upgrade() else {
                    break;
                };
                let mut session = session.borrow_mut();
                let private = session.backend.private_input();
                session.relay.set_private(private);
                if previous != private {
                    previous = private;
                    let mut frame = session.frame;
                    drop(session);
                    frame += 1;
                }
            }
        });
        session
    }
}

/// Sessions shared by the extension and every mounted panel instance.
#[derive(Clone, Copy)]
pub struct Sessions {
    pub list: Signal<Vec<Rc<RefCell<NativeSession>>>>,
    pub active: Signal<Option<SessionId>>,
    /// The last command handled: a remounted panel must not start the last
    /// New Terminal again (#12).
    pub handled: Signal<u64>,
}

impl PartialEq for Sessions {
    fn eq(&self, o: &Self) -> bool {
        self.list == o.list && self.active == o.active
    }
}

impl Sessions {
    fn toggle_sharing(self) {
        if let Some(s) = self.active.peek().and_then(|id| {
            self.list
                .peek()
                .iter()
                .find(|s| s.borrow().id == id)
                .cloned()
        }) {
            let mut s = s.borrow_mut();
            s.relay.toggle_sharing();
            let mut frame = s.frame;
            drop(s);
            frame += 1;
        }
    }
}

pub struct NativeTerminalExtension {
    sessions: Sessions,
}

impl Default for NativeTerminalExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeTerminalExtension {
    pub fn new() -> Self {
        Self {
            sessions: Sessions {
                list: Signal::new_in_scope(Vec::new(), ScopeId::ROOT),
                active: Signal::new_in_scope(None, ScopeId::ROOT),
                handled: Signal::new_in_scope(0, ScopeId::ROOT),
            },
        }
    }
}

impl Extension for NativeTerminalExtension {
    fn locales(&self) -> moonkale_ext_api::i18n::Locales {
        L
    }

    fn manifest(&self) -> Manifest {
        Manifest::opt_in(
            "dev.moonkale.editor-terminal-native",
            "Terminal (Rust)",
            "A terminal panel without JavaScript: a vt100 screen drawn by Dioxus. Same shells as the xterm.js panel; pick one under Settings → Terminal.",
        )
        .with_permissions(&["run-commands"])
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        vec![
            PanelContribution::new(PANEL_ID, t!(ws, L, "tn-title"), PanelHome::Bottom)
                .closable(true)
                .activity(
                    Activity::new("terminal", 71, t!(ws, L, "tn-title"))
                        .badge(self.sessions.list.read().len() as u32),
                ),
        ]
    }

    fn preview(
        &self,
        panel_id: &str,
        ws: Workspace,
        _size: moonkale_ext_api::preview::PreviewSize,
    ) -> Option<Element> {
        let _ = (panel_id, ws);
        let active = (*self.sessions.active.peek())?;
        let sessions = self.sessions.list.peek();
        let session = sessions.iter().find(|s| s.borrow().id == active)?.clone();
        Some(rsx! { PrivatePreview { ws, session } })
    }

    fn commands(&self, ws: Workspace) -> Vec<CommandContribution> {
        vec![CommandContribution::new(
            "terminalNative.pauseSharing",
            t!(ws, L, "terminal-pause-sharing-command"),
        )]
    }

    fn run_command(&self, id: &str, _ws: Workspace) {
        if id == "terminalNative.pauseSharing" {
            self.sessions.toggle_sharing();
        }
    }

    fn render(&self, _panel_id: &str, ws: Workspace) -> Element {
        rsx! { NativeTerminalPanel { ws, sessions: self.sessions } }
    }

    // Milestone 13: the same chooser setting as the xterm.js panel.
    // Which terminal opens is Settings → Which extension (Milestone 15).
}

async fn start_session(mut ws: Workspace, mut sessions: Sessions, cwd: Option<String>) {
    let Some(spawn_fn) = ws.spawn_terminal() else {
        ws.set_status(t!(ws, L, "terminal-unavailable"));
        return;
    };
    match spawn_fn(cwd.clone(), 80, 24).await {
        Ok(backend) => {
            let id = SessionId::fresh();
            let title = backend.title();
            let session = NativeSession::new(Session {
                id,
                title,
                cwd,
                backend,
            })
            .start(&ws.shared_state(LiveRuns::default));
            sessions.list.with_mut(|l| l.push(session));
            sessions.active.set(Some(id));
        }
        Err(e) => ws.set_status(t!(ws, L, "terminal-failed", error = e.to_string())),
    }
}

#[component]
pub fn NativeTerminalPanel(ws: Workspace, sessions: Sessions) -> Element {
    let mut sessions = sessions;
    // View → New Terminal, routed to this implementation (Milestone 12).
    moonkale_ext_api::crash::use_effect(move || {
        let (seq, cmd) = *ws.shell.commands.read();
        let mut handled = sessions.handled;
        if seq <= *handled.peek() {
            return;
        }
        handled.set(seq);
        if cmd == Some(Command::NewTerminalIn("native")) {
            let cwd = ws.processes.terminal_cwd.peek().clone();
            moonkale_ext_api::crash::spawn(start_session(ws, sessions, cwd));
        }
    });
    let list = sessions.list.read().clone();
    let active = *sessions.active.read();
    let available = ws.spawn_terminal().is_some();
    let paused = list
        .iter()
        .find(|s| Some(s.borrow().id) == active)
        .is_some_and(|s| {
            let s = s.borrow();
            let _ = (s.frame)();
            s.relay.sharing_paused()
        });
    rsx! {
        moonkale_ext_api::Stylesheet { href: CSS }
        div { class: "mk-tn",
            div { class: "mk-tn-tabs",
                for s in list.iter() {
                    {
                        let id = s.borrow().id;
                        let title = s.borrow().title.clone();
                        rsx! {
                            span { key: "{id.0}", class: if active == Some(id) { "mk-tn-tab mk-tn-tab-active" } else { "mk-tn-tab" },
                                onclick: moonkale_ext_api::crash::event(move |_| sessions.active.set(Some(id))),
                                "{title}"
                                button { class: "mk-tn-close", title: t!(ws, L, "terminal-close"), onclick: moonkale_ext_api::crash::event(move |e: dioxus::prelude::MouseEvent| {
                                    e.stop_propagation();
                                    sessions.list.with_mut(|l| l.retain(|s| s.borrow().id != id));
                                    if sessions.active.peek().as_ref() == Some(&id) {
                                        let next = sessions.list.peek().last().map(|s| s.borrow().id);
                                        sessions.active.set(next);
                                    }
                                }), "×" }
                            }
                        }
                    }
                }
                moonkale_ext_api::icons::ToolbarActions {
                    primary: rsx! { button { class: "mk-tn-new", disabled: !available, title: t!(ws, L, "tn-new"),
                    onclick: moonkale_ext_api::crash::event(move |_| { ws.processes.terminal_cwd.set(None); moonkale_ext_api::crash::spawn(start_session(ws, sessions, None)); }), "+" } },


                button { class: "mk-tn-sharing", aria_pressed: paused, onclick: move |_| sessions.toggle_sharing(),
                    if paused { {t!(ws, L, "terminal-resume-sharing")} } else { {t!(ws, L, "terminal-pause-sharing")} }
                }

                }
            }
            if list.is_empty() {
                p { class: "mk-muted mk-tn-empty", if available { {t!(ws, L, "tn-empty")} } else { {t!(ws, L, "terminal-unavailable")} } }
            }
            for s in list.iter() {
                {
                    let id = s.borrow().id;
                    rsx! { SessionView { key: "{id.0}", ws, session: s.clone(), visible: active == Some(id) } }
                }
            }
        }
    }
}

/// A cell run: text with one style.
#[derive(Clone, PartialEq)]
struct Run {
    text: String,
    class: String,
    style: String,
}

fn color_css(c: vt100::Color, fg: bool) -> (Option<u8>, Option<String>) {
    match c {
        vt100::Color::Default => (None, None),
        vt100::Color::Idx(i) if i < 16 => (Some(i), None),
        vt100::Color::Idx(i) => {
            let (r, g, b) = idx_rgb(i);
            (
                None,
                Some(format!(
                    "{}:rgb({r},{g},{b});",
                    if fg { "color" } else { "background" }
                )),
            )
        }
        vt100::Color::Rgb(r, g, b) => (
            None,
            Some(format!(
                "{}:rgb({r},{g},{b});",
                if fg { "color" } else { "background" }
            )),
        ),
    }
}

/// The xterm 256-colour cube and greys for indices 16..=255.
fn idx_rgb(i: u8) -> (u8, u8, u8) {
    if i >= 232 {
        let v = 8 + (i - 232) * 10;
        return (v, v, v);
    }
    let i = i.saturating_sub(16);
    let step = |n: u8| if n == 0 { 0 } else { 55 + n * 40 };
    (step(i / 36), step((i / 6) % 6), step(i % 6))
}

/// The visible screen as rows of runs; the cursor cell carries `mk-tn-cursor`.
fn rows_of(screen: &vt100::Screen, show_cursor: bool) -> Vec<Vec<Run>> {
    let (rows, cols) = screen.size();
    let (cr, cc) = screen.cursor_position();
    let cursor_on = show_cursor && !screen.hide_cursor() && screen.scrollback() == 0;
    let mut out = Vec::with_capacity(rows as usize);
    for r in 0..rows {
        let mut runs: Vec<Run> = Vec::new();
        let mut c = 0u16;
        while c < cols {
            let Some(cell) = screen.cell(r, c) else {
                break;
            };
            if cell.is_wide_continuation() {
                c += 1;
                continue;
            }
            let mut class = String::new();
            let mut style = String::new();
            let (fg_idx, fg_css) = color_css(cell.fgcolor(), true);
            let (bg_idx, bg_css) = color_css(cell.bgcolor(), false);
            if let Some(i) = fg_idx {
                class.push_str(&format!(" mk-tn-fg{i}"));
            }
            if let Some(i) = bg_idx {
                class.push_str(&format!(" mk-tn-bg{i}"));
            }
            if let Some(s) = fg_css {
                style.push_str(&s);
            }
            if let Some(s) = bg_css {
                style.push_str(&s);
            }
            if cell.bold() {
                class.push_str(" mk-tn-b");
            }
            if cell.dim() {
                class.push_str(" mk-tn-dim");
            }
            if cell.italic() {
                class.push_str(" mk-tn-i");
            }
            if cell.underline() {
                class.push_str(" mk-tn-u");
            }
            if cell.inverse() {
                class.push_str(" mk-tn-inv");
            }
            if cursor_on && r == cr && c == cc {
                class.push_str(" mk-tn-cursor");
            }
            let text = if cell.has_contents() {
                cell.contents().to_string()
            } else {
                " ".to_string()
            };
            let is_cursor = cursor_on && r == cr && c == cc;
            match runs.last_mut() {
                Some(last) if last.class == class && last.style == style && !is_cursor => {
                    last.text.push_str(&text)
                }
                _ => runs.push(Run { text, class, style }),
            }
            c += 1;
        }
        // Trailing blanks are not worth spans.
        while let Some(last) = runs.last() {
            if last.class.is_empty() && last.style.is_empty() && last.text.trim().is_empty() {
                runs.pop();
            } else {
                break;
            }
        }
        out.push(runs);
    }
    out
}

#[component]
fn SessionView(ws: Workspace, session: Rc<RefCell<NativeSession>>, visible: bool) -> Element {
    let frame = session.borrow().frame;
    let mut paste: Signal<Option<String>> = use_signal(|| None);
    let paste_session = session.clone();
    let paste_confirm = session.clone();
    let paste_mode = session.clone();
    moonkale_ext_api::crash::use_effect(move || {
        let _ = frame();
        if !paste_mode.borrow().backend.private_input() && paste.peek().is_some() {
            paste.set(None);
        }
    });
    let element_id = format!("mk-tn-{}", session.borrow().id.0);
    let paste_id = element_id.clone();
    moonkale_ext_api::crash::use_future(move || {
        let paste_session = paste_session.clone();
        let id = serde_json::to_string(&paste_id).unwrap();
        async move {
            let mut eval = dioxus::document::eval(&format!(
                r#"
                let el;
                while (!(el = document.getElementById({id}))) await new Promise(r => setTimeout(r, 20));
                el.addEventListener("paste", e => {{
                    e.preventDefault(); e.stopImmediatePropagation();
                    dioxus.send((e.clipboardData?.getData("text/plain") || "").slice(0, 65536));
                }}, true);
            "#
            ));
            while let Ok(text) = eval.recv::<String>().await {
                if paste_session.borrow().backend.private_input() {
                    paste.set(Some(text));
                } else {
                    paste_session.borrow().backend.write(text.as_bytes());
                }
            }
        }
    });
    let mut mounted: Signal<Option<Rc<MountedData>>> = use_signal(|| None);
    let mut cell_size: Signal<(f64, f64)> = use_signal(|| (8.0, 17.0));
    let mut probe: Signal<Option<Rc<MountedData>>> = use_signal(|| None);
    let mut focused = use_signal(|| false);

    // Measure the container and the cell probe → rows × cols.
    let measure = {
        let session = session.clone();
        move || {
            let (Some(m), Some(p)) = (mounted.peek().clone(), probe.peek().clone()) else {
                return;
            };
            let session = session.clone();
            moonkale_ext_api::crash::spawn(async move {
                let (Ok(rect), Ok(pr)) = (m.get_client_rect().await, p.get_client_rect().await)
                else {
                    return;
                };
                // A hidden view (another tile's or layout's copy, display: none)
                // measures 0 × 0 and must not shrink the shared screen.
                if rect.size.width < 1.0 || rect.size.height < 1.0 || pr.size.width < 1.0 {
                    return;
                }
                let cw = (pr.size.width / 10.0).max(1.0);
                let ch = pr.size.height.max(1.0);
                cell_size.set((cw, ch));
                let cols = ((rect.size.width - 8.0) / cw).floor().max(10.0) as u16;
                let rows = ((rect.size.height - 8.0) / ch).floor().max(3.0) as u16;
                let mut s = session.borrow_mut();
                if s.parser.screen().size() != (rows, cols) {
                    s.parser.screen_mut().set_size(rows, cols);
                    s.backend.resize(cols, rows);
                    let mut f = s.frame;
                    drop(s);
                    f += 1;
                }
            });
        }
    };

    let _ = frame();
    let (rows, app_cursor) = {
        let s = session.borrow();
        (
            rows_of(s.parser.screen(), focused()),
            s.parser.screen().application_cursor(),
        )
    };
    let s_key = session.clone();
    let s_click = session.clone();
    let s_wheel = session.clone();
    let measure_mount = measure.clone();
    let measure_resize = measure.clone();
    let measure_tick = measure.clone();
    let measure_probe = measure;
    let (cw, ch) = cell_size();

    rsx! {
        if visible && session.borrow().backend.private_input() {
            span { class: "mk-term-private", role: "status", aria_label: t!(ws, L, "terminal-password-prompt"), "🔒 " {t!(ws, L, "terminal-password-prompt")} }
        }
        if visible && paste.read().is_some() {
            div { class: "mk-term-confirm", role: "alertdialog", onkeydown: move |e: KeyboardEvent| { if e.key() == Key::Escape { e.stop_propagation(); e.prevent_default(); paste.set(None); } }, aria_label: t!(ws, L, "terminal-confirm-paste"),
                p { {t!(ws, L, "terminal-confirm-paste")} }
                button { class: "mk-btn", onclick: move |_| { let text = paste.write().take(); if let Some(text) = text { let session = paste_confirm.borrow(); if session.backend.private_input() { session.backend.write(text.as_bytes()); } } }, {t!(ws, L, "terminal-paste")} }
                button { class: "mk-btn", onmounted: move |event: MountedEvent| { moonkale_ext_api::crash::spawn(async move { let _ = event.data().set_focus(true).await; }); }, onclick: move |_| paste.set(None), {t!(ws, L, "terminal-cancel")} }
            }
        }
        div {
            id: "{element_id}",
            class: if visible { "mk-tn-screen" } else { "mk-tn-screen mk-tn-hidden" },
            class: if focused() { "mk-tn-focused" },
            tabindex: 0,
            onmounted: moonkale_ext_api::crash::event(move |e: dioxus::prelude::MountedEvent| {
                mounted.set(Some(e.data()));
                measure_mount();
                // The webview does not always deliver `onresize` for a tile
                // that grows or shrinks later (P-112): measure on a timer too.
                let measure_tick = measure_tick.clone();
                moonkale_ext_api::crash::spawn(async move {
                    loop {
                        crate::sleep_ms(600).await;
                        measure_tick();
                    }
                });
            }),
            onresize: moonkale_ext_api::crash::event(move |_| measure_resize()),
            onfocus: moonkale_ext_api::crash::event(move |_| focused.set(true)),
            onblur: moonkale_ext_api::crash::event(move |_| focused.set(false)),
            onkeydown: moonkale_ext_api::crash::event(move |e: KeyboardEvent| {
                let m = e.modifiers();
                let key = e.key().to_string();
                // Leave the browser's own copy/paste and the app's palette alone.
                if m.ctrl() && m.shift() {
                    return;
                }
                // Control bytes come from Ctrl on every platform; Cmd on a Mac is
                // the app's (copy, palette), never a control character (spec 027).
                if m.meta() && !m.ctrl() {
                    return;
                }
                if let Some(bytes) = encode(&key, m.ctrl(), m.alt(), m.shift(), app_cursor) {
                    e.prevent_default();
                    e.stop_propagation();
                    let s = s_key.borrow();
                    s.backend.write(&bytes);
                    if s.parser.screen().scrollback() != 0 {
                        drop(s);
                        s_key.borrow_mut().parser.screen_mut().set_scrollback(0);
                    }
                }
            }),
            onwheel: moonkale_ext_api::crash::event(move |e: WheelEvent| {
                let dy = match e.delta() {
                    WheelDelta::Pixels(v) => v.y / ch,
                    WheelDelta::Lines(v) => v.y,
                    WheelDelta::Pages(v) => v.y * 20.0,
                };
                let lines = dy.round() as i64;
                if lines == 0 { return; }
                e.prevent_default();
                let mut s = s_wheel.borrow_mut();
                let cur = s.parser.screen().scrollback() as i64;
                let next = (cur - lines).clamp(0, SCROLLBACK as i64) as usize;
                s.parser.screen_mut().set_scrollback(next);
                let mut f = s.frame;
                drop(s);
                f += 1;
            }),
            // Ten `M`s: the cell size is one tenth of this span's box.
            span { class: "mk-tn-probe", onmounted: moonkale_ext_api::crash::event(move |e: dioxus::prelude::MountedEvent| { probe.set(Some(e.data())); measure_probe(); }), "MMMMMMMMMM" }
            div { class: "mk-tn-grid", style: "--mk-tn-cw: {cw}px; --mk-tn-ch: {ch}px;",
                for (r, runs) in rows.iter().enumerate() {
                    div { key: "{r}", class: "mk-tn-row",
                        // Ctrl+click on a row: open the first file link in it.
                        onclick: moonkale_ext_api::crash::event({
                            let s_click = s_click.clone();
                            move |e: MouseEvent| {
                                if !moonkale_ext_api::keys::primary(&e.modifiers()) { return; }
                                let text = {
                                    let s = s_click.borrow();
                                    let screen = s.parser.screen();
                                    let (_, cols) = screen.size();
                                    screen.contents_between(r as u16, 0, r as u16, cols)
                                };
                                if let Some(link) = links::find(&text).into_iter().next() {
                                    moonkale_ext_api::crash::spawn(async move { let _ = ws.open_relative_path(&link.path).await; });
                                }
                            }
                        }),
                        for (i, run) in runs.iter().enumerate() {
                            span { key: "{i}", class: "mk-tn-run{run.class}", style: "{run.style}", "{run.text}" }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PrivatePreview(ws: Workspace, session: Rc<RefCell<NativeSession>>) -> Element {
    let mut text = use_signal(|| session.borrow().relay.preview());
    let mut mode = use_signal(|| {
        let s = session.borrow();
        (s.backend.private_input(), s.relay.sharing_paused())
    });
    moonkale_ext_api::crash::use_future(move || {
        let session = session.clone();
        async move {
            loop {
                crate::sleep_ms(100).await;
                let next = {
                    let s = session.borrow();
                    (s.backend.private_input(), s.relay.sharing_paused())
                };
                if next != *mode.peek() {
                    text.set(String::new());
                    mode.set(next);
                }
            }
        }
    });
    let (private, paused) = mode();
    let body = if private {
        t!(ws, L, "terminal-password-prompt")
    } else if paused {
        t!(ws, L, "terminal-sharing-paused")
    } else {
        text()
    };
    rsx! { {moonkale_ext_api::preview::text(&body)} }
}
