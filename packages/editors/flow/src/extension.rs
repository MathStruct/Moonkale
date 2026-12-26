use crate::panel::FlowPanel;
use crate::L;
use dioxus::prelude::*;
use moonkale_ext_api::prelude::*;

/// Same scheme as the code editor so tabs, closing and `active_panel` agree.
pub const EDITOR_PREFIX: &str = "editor:";

/// `*.flow.json` documents belong to the flow editor.
pub fn is_flow(node: &Node) -> bool {
    node.native_key
        .to_ascii_lowercase()
        .ends_with(moonkale_ext_api::flow::Flow::EXTENSION)
}

pub struct FlowExtension;

impl Extension for FlowExtension {
    fn locales(&self) -> moonkale_ext_api::i18n::Locales {
        L
    }

    fn manifest(&self) -> Manifest {
        Manifest::opt_in(
            "dev.moonkale.editor-flow",
            "Flow editor",
            "Drag-and-drop blocks wired by typed ports (*.flow.json). Block libraries come from other extensions.",
        )
        .with_permissions(&["write-files", "run-commands"])
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        ws.docs
            .open
            .read()
            .iter()
            .filter(|(_, d)| is_flow(&d.read().node))
            .map(|(id, doc)| {
                let d = doc.read();
                PanelContribution::new(
                    format!("{EDITOR_PREFIX}{id}"),
                    d.node.label.clone(),
                    PanelHome::Main,
                )
                .closable(true)
                .dirty(d.dirty())
                .node(*id)
            })
            .collect()
    }

    /// Its own format, above the code editors (Milestone 18 phase 2).
    fn claims(&self, node: &moonkale_core::Node) -> Option<u8> {
        (is_flow(node)).then_some(50)
    }

    fn preview(
        &self,
        panel_id: &str,
        ws: Workspace,
        _size: moonkale_ext_api::preview::PreviewSize,
    ) -> Option<Element> {
        let node = ws
            .linked_content(panel_id)
            .or_else(|| panel_id.rsplit(':').next()?.parse().ok())?;
        let doc = ws.document(node)?;
        if !moonkale_ext_api::preview::allowed_path(&doc.peek().node.native_key) {
            return None;
        }
        let id = if panel_id.starts_with("lead:") {
            format!("mk-flow-{node}-{}", panel_id.replace(':', "-"))
        } else {
            format!("mk-flow-{node}")
        };
        moonkale_ext_api::preview::graph(id, true)
    }

    fn render(&self, panel_id: &str, ws: Workspace) -> Element {
        match panel_id
            .strip_prefix(EDITOR_PREFIX)
            .and_then(|s| s.parse::<NodeId>().ok())
        {
            Some(node) => rsx! { FlowPanel { ws, node } },
            None => rsx! { "unknown panel {panel_id}" },
        }
    }

    fn on_panel_closed(&self, panel_id: &str, ws: Workspace) {
        if let Some(node) = panel_id
            .strip_prefix(EDITOR_PREFIX)
            .and_then(|s| s.parse::<NodeId>().ok())
        {
            ws.close_node(node);
        }
    }
}
