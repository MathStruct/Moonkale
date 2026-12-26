//! Run (WP-10): starts the file a flow generated, by typing its command into a
//! Moonkale terminal in the flow's folder. It is a shortcut for the reader, not
//! another way to start programs: whatever decides about a terminal (the
//! extension, the server's `MOONKALE_TERMINAL`, its root) decides here too, and
//! the run is found in that terminal as any other is (ADR-0036).
//!
//! The generated code holds the flow's parameters, so a flow someone else wrote
//! is code. Nothing starts before the reader has seen the command and clicked
//! a second time.

use crate::run::RunView;
use crate::L;
use dioxus::prelude::*;
use moonkale_core::{Node, NodeId};
use moonkale_ext_api::prelude::{Extension, SourceId};
use moonkale_ext_api::{t, Workspace};
use moonkale_live::LiveRuns;
use std::collections::HashMap;

/// The terminal that takes over a session started here.
const TERMINAL: &str = "dev.moonkale.editor-terminal";
/// The longest command that is typed.
const COMMAND_BYTES: usize = 200;

/// A generated file that waits for the reader's word.
#[derive(Clone, PartialEq)]
pub(crate) struct Ready {
    /// The folder it is run in.
    pub dir: String,
    pub file: String,
    pub command: String,
    /// The generated file, to be read before it is run.
    pub node: Node,
}

/// What was asked and started from one flow.
#[derive(Clone, Default)]
pub(crate) struct Launch {
    pub ready: Option<Ready>,
    /// The terminal the last start opened.
    pub terminal: Option<u64>,
}

/// The window's launches by the flow's node: every view of a flow asks and
/// follows the same, also one that is opened again.
#[derive(Clone, Copy)]
pub(crate) struct Launches(Signal<HashMap<NodeId, Launch>>);

impl Launches {
    pub fn of(ws: Workspace) -> Self {
        ws.shared_state(|| Launches(Signal::new_in_scope(HashMap::new(), ScopeId::ROOT)))
    }

    /// The terminal the flow's last start opened.
    pub fn terminal(self, flow: NodeId) -> Option<u64> {
        self.0.read().get(&flow)?.terminal
    }

    fn ready(self, flow: NodeId) -> Option<Ready> {
        self.0.read().get(&flow)?.ready.clone()
    }

    /// Asks, or with `None` no longer asks.
    pub fn ask(mut self, flow: NodeId, ready: Option<Ready>) {
        self.0
            .with_mut(|all| all.entry(flow).or_default().ready = ready);
    }

    fn started(mut self, flow: NodeId, terminal: u64) {
        self.0
            .with_mut(|all| all.entry(flow).or_default().terminal = Some(terminal));
    }
}

/// A library says how its file is run. Only words that mean the same in every
/// shell are typed.
pub(crate) fn is_plain(command: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || " _.-/".contains(c);
    command.len() <= COMMAND_BYTES
        && command.chars().all(plain)
        && command.starts_with(|c: char| c.is_ascii_alphanumeric())
}

/// What a repository may call a folder that a program is started in. The name
/// is not typed (it is the terminal's working directory), so any language's
/// letters are fine; a control character would only disguise it.
pub(crate) fn is_folder(dir: &str) -> bool {
    !dir.chars().any(char::is_control)
}

/// Windows' `cmd` looks in the working directory before the `PATH`: the names
/// that would run instead of the command's program.
pub(crate) fn shadows(command: &str) -> Vec<String> {
    let program = command.split(' ').next().unwrap_or_default();
    ["", ".exe", ".bat", ".cmd", ".com"]
        .map(|ending| format!("{program}{ending}"))
        .to_vec()
}

/// The folder a flow's file is in, when it is one a terminal can start in.
pub(crate) fn folder(source: &SourceId, dir: &str) -> Option<String> {
    let root = source.as_str().strip_prefix("folder:")?;
    Some(if dir.is_empty() {
        root.to_string()
    } else {
        format!("{root}/{dir}")
    })
}

/// Whether this window may start programs from a flow.
pub(crate) fn may_run(ws: Workspace, source: &SourceId) -> bool {
    let settings = ws.settings.resolved.read();
    let manifest = crate::FlowExtension.manifest();
    ws.spawn_terminal().is_some()
        && folder(source, "").is_some()
        && settings.extensions.is_enabled_id(TERMINAL, true)
        && settings
            .extensions
            .granted(&manifest)
            .iter()
            .any(|p| p == "run-commands")
}

/// Opens a terminal in the folder, types the command and hands the terminal to
/// its panel.
async fn start(mut ws: Workspace, flow: NodeId, ready: Ready, view: Signal<RunView>) {
    let Some(spawn) = ws.spawn_terminal() else {
        return;
    };
    let runs = ws.shared_state(LiveRuns::default);
    match spawn(Some(ready.dir.clone()), 100, 30).await {
        Ok(backend) => {
            let id = moonkale_terminal::SessionId::fresh();
            crate::run::follow(view, &runs);
            Launches::of(ws).started(flow, id.0);
            backend.write(format!("{}\r", ready.command).as_bytes());
            ws.adopt_terminal(moonkale_terminal::Session {
                id,
                title: ready.file,
                cwd: Some(ready.dir),
                backend,
            });
        }
        Err(e) => ws.set_status(t!(ws, L, "flow-start-failed", error = e)),
    }
}

/// The question before a start: the command, the file and the two answers.
#[component]
pub(crate) fn StartBar(ws: Workspace, flow: NodeId, view: Signal<RunView>) -> Element {
    let launches = Launches::of(ws);
    let Some(asked) = launches.ready(flow) else {
        return rsx! {};
    };
    let file = asked.node.clone();
    let name = asked.file.clone();
    rsx! {
        div { class: "mk-flow-start", role: "group", "aria-label": t!(ws, L, "flow-start-title"),
            span { {t!(ws, L, "flow-start-ask")} }
            code { class: "mk-flow-start-command", title: "{asked.dir}", "{asked.command}" }
            button { class: "mk-btn mk-btn-primary mk-flow-start-yes",
                onclick: moonkale_ext_api::crash::event(move |_| {
                    launches.ask(flow, None);
                    moonkale_ext_api::crash::spawn(start(ws, flow, asked.clone(), view));
                }),
                {t!(ws, L, "flow-start-yes")}
            }
            button { class: "mk-btn mk-flow-start-view",
                onclick: moonkale_ext_api::crash::event(move |_| {
                    let file = file.clone();
                    moonkale_ext_api::crash::spawn(async move {
                        let _ = ws.open_node(file).await;
                    });
                }),
                {t!(ws, L, "flow-run-open", name = name.clone())}
            }
            button { class: "mk-btn mk-flow-start-no",
                onclick: moonkale_ext_api::crash::event(move |_| launches.ask(flow, None)),
                {t!(ws, L, "flow-start-no")}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_commands_are_typed() {
        assert!(is_plain("julia inference.jl"));
        for bad in [
            "",
            " julia a.jl",
            "-c x",
            "julia a.jl; rm x",
            "julia a.jl\n",
            "julia $(x).jl",
            "julia `x`.jl",
            "julia a.jl | sh",
            "julia 'a'.jl",
        ] {
            assert!(!is_plain(bad), "{bad:?}");
        }
        assert!(!is_plain(&"a".repeat(COMMAND_BYTES + 1)));
    }

    #[test]
    fn folders_and_look_alikes() {
        assert!(is_folder("/home/a b/模型;$(x)"));
        assert!(!is_folder("/a\n/b"));
        assert_eq!(
            shadows("julia model.jl"),
            ["julia", "julia.exe", "julia.bat", "julia.cmd", "julia.com"]
        );
    }
}
