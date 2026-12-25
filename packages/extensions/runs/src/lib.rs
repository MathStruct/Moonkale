//! Runs (WP-38, LT-13, ADR-0037): keeps a record of every run that a Moonkale
//! terminal shows (`moonkale_live::LiveRuns`), and a panel that lists them,
//! says what came out, pins and deletes.
//!
//! Off until enabled: nothing is kept before.

mod keep;
mod panel;
mod record;

use dioxus::prelude::*;
use moonkale_ext_api::i18n::Locales;
use moonkale_ext_api::prelude::*;
use moonkale_ext_api::{t, Command};

pub(crate) static L: Locales = &[
    ("en", include_str!("../locales/en.ftl")),
    ("de", include_str!("../locales/de.ftl")),
    ("zh-CN", include_str!("../locales/zh-CN.ftl")),
];
const CSS: Asset = asset!("/assets/runs.css");
const PANEL_ID: &str = "runs";

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct RunsState {
    /// Goes up when a run was written that begins or is over.
    tick: Signal<u64>,
}

pub struct RunsExtension {
    state: RunsState,
}

impl Default for RunsExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl RunsExtension {
    pub fn new() -> Self {
        let tick = Signal::new_in_scope(0, ScopeId::ROOT);
        Self {
            state: RunsState { tick },
        }
    }
}

impl Extension for RunsExtension {
    fn manifest(&self) -> Manifest {
        Manifest::opt_in(
            "dev.moonkale.runs",
            "Runs",
            "Keeps a record of every model run that a terminal shows: what it was started with, its values over the steps and how it ended.",
        )
    }

    fn locales(&self) -> Locales {
        L
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        let title = t!(ws, L, "runs-title");
        vec![
            PanelContribution::new(PANEL_ID, title.clone(), PanelHome::Side)
                .closable(true)
                .activity(Activity::new("runs", 56, title).phone_secondary()),
        ]
    }

    fn render(&self, _panel_id: &str, ws: Workspace) -> Element {
        let state = self.state;
        rsx! { panel::RunsPanel { ws, state } }
    }

    fn background(&self, ws: Workspace) -> Option<Element> {
        let state = self.state;
        Some(rsx! { record::Recording { ws, state } })
    }

    fn commands(&self, ws: Workspace) -> Vec<CommandContribution> {
        vec![CommandContribution::new(
            "runs.show",
            t!(ws, L, "runs-show"),
        )]
    }

    fn run_command(&self, id: &str, mut ws: Workspace) {
        if id == "runs.show" {
            ws.dispatch(Command::ShowPanel(PANEL_ID));
        }
    }
}
