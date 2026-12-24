//! Reviews (WP-81, ADR-0033): the flashcards and exercises the MathStruct sites publish, asked on
//! the days that follow from the learner's history. Formats and dates are those of the learning
//! app (`moonkale-learning`); the two exchange their history as a file.
//!
//! Off until enabled. The panel at the side has the day and what was chosen; a card is asked in
//! the main area.

mod card;
mod desk;
mod fetch;
mod keep;
mod side;

use desk::{Desk, DeskHandle};
use dioxus::prelude::*;
use moonkale_ext_api::i18n::Locales;
use moonkale_ext_api::prelude::*;
use moonkale_ext_api::{t, Command};

pub(crate) static L: Locales = &[
    ("en", include_str!("../locales/en.ftl")),
    ("de", include_str!("../locales/de.ftl")),
    ("zh-CN", include_str!("../locales/zh-CN.ftl")),
];
const CSS: Asset = asset!("/assets/review.css");

const PANEL_ID: &str = "review";
const CARD_ID: &str = "review-card";

pub(crate) fn manifest() -> Manifest {
    Manifest::opt_in(
        "dev.moonkale.review",
        "Review",
        "Flashcards and exercises of the MathStruct sites, asked when they are due. Gets them from mathstruct.org.",
    )
    .with_permissions(&["network"])
}

/// What is asked in the main area.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Asking {
    /// The day's cards, one after the other.
    Today,
    /// One of the open cards.
    One(String),
}

/// The answer just given, to take back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Last {
    event: String,
    said: String,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ReviewState {
    desk: Signal<Desk>,
    asking: Signal<Option<Asking>>,
    last: Signal<Option<Last>>,
}

impl ReviewState {
    fn ask(mut self, mut ws: Workspace, what: Asking) {
        self.asking.set(Some(what));
        ws.dispatch(Command::ShowPanel(CARD_ID));
    }
    fn handle(self, ws: Workspace) -> DeskHandle {
        DeskHandle {
            desk: self.desk,
            ws,
        }
    }
    /// Loads the desk the first time a panel is shown.
    fn use_desk(self, ws: Workspace) -> DeskHandle {
        let handle = self.handle(ws);
        moonkale_ext_api::crash::use_effect(move || {
            let desk = self.desk.peek();
            if !desk.loaded && !desk.busy {
                drop(desk);
                handle.run(handle.start());
            }
        });
        handle
    }
}

pub struct ReviewExtension {
    state: ReviewState,
}

impl Default for ReviewExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl ReviewExtension {
    pub fn new() -> Self {
        Self {
            state: ReviewState {
                desk: Signal::new_in_scope(Desk::default(), ScopeId::ROOT),
                asking: Signal::new_in_scope(None, ScopeId::ROOT),
                last: Signal::new_in_scope(None, ScopeId::ROOT),
            },
        }
    }
}

impl Extension for ReviewExtension {
    fn manifest(&self) -> Manifest {
        manifest()
    }

    fn locales(&self) -> Locales {
        L
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        let title = t!(ws, L, "review-title");
        let mut panels = vec![
            PanelContribution::new(PANEL_ID, title.clone(), PanelHome::Side)
                .closable(true)
                .activity(Activity::new("cards", 55, title).phone_secondary()),
        ];
        if self.state.asking.read().is_some() {
            let title = t!(ws, L, "review-card");
            panels.push(PanelContribution::new(CARD_ID, title, PanelHome::Main).closable(true));
        }
        panels
    }

    fn render(&self, panel_id: &str, ws: Workspace) -> Element {
        let state = self.state;
        if panel_id == CARD_ID {
            return rsx! { card::CardPanel { ws, state } };
        }
        rsx! { side::SidePanel { ws, state } }
    }

    fn on_panel_closed(&self, panel_id: &str, _ws: Workspace) {
        if panel_id == CARD_ID {
            let mut asking = self.state.asking;
            asking.set(None);
            let mut last = self.state.last;
            last.set(None);
        }
    }

    fn commands(&self, ws: Workspace) -> Vec<CommandContribution> {
        vec![
            CommandContribution::new("review.show", t!(ws, L, "review-show")),
            CommandContribution::new("review.today", t!(ws, L, "review-today-command")),
        ]
    }

    fn run_command(&self, id: &str, mut ws: Workspace) {
        match id {
            "review.show" => ws.dispatch(Command::ShowPanel(PANEL_ID)),
            "review.today" => self.state.ask(ws, Asking::Today),
            _ => {}
        }
    }
}
