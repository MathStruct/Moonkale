use crate::panel::TablePanel;
use crate::L;
use dioxus::prelude::*;
use moonkale_core::{Node, NodeId, NodeKind, SourceDescriptor};
use moonkale_ext_api::prelude::*;
use moonkale_ext_api::t;

pub const PANEL_PREFIX: &str = "table:";
/// The command that opens the query box on a whole source's graph, followed
/// by the source's id.
const DATALOG_COMMAND: &str = "table.datalog:";
/// The native key of the view that command opens: no node of the source, only
/// the query box's place (no source uses the key).
pub const GRAPH_KEY: &str = "datalog:";

/// The view a graph query is written in. It is a `Table` node so that this
/// panel draws it.
fn graph_view(source: &SourceDescriptor, label: String) -> Node {
    Node {
        id: NodeId::derive(&source.id, GRAPH_KEY),
        source: source.id.clone(),
        kind: NodeKind::Table,
        label,
        native_key: GRAPH_KEY.into(),
        content: None,
        version: Default::default(),
        props: Default::default(),
    }
}

pub struct TableExtension;

impl TableExtension {
    pub fn panel_id(node: NodeId) -> String {
        format!("{PANEL_PREFIX}{node}")
    }
    fn node_of(panel_id: &str) -> Option<NodeId> {
        panel_id.strip_prefix(PANEL_PREFIX)?.parse().ok()
    }
}

impl Extension for TableExtension {
    fn locales(&self) -> moonkale_ext_api::i18n::Locales {
        L
    }

    fn manifest(&self) -> Manifest {
        Manifest::optional(
            "dev.moonkale.editor-table",
            "Tables",
            "SQL / Cypher / Datalog query box and result grid.",
        )
    }

    /// One command for each open source that has a graph: a folder's index, a
    /// Sophia store and a database have no table to open the query box from.
    fn commands(&self, ws: Workspace) -> Vec<CommandContribution> {
        ws.sources
            .open
            .read()
            .iter()
            .filter(|s| moonkale_graph_query::offered(&s.descriptor))
            .map(|s| {
                let name = s.descriptor.display_name.clone();
                CommandContribution::new(
                    format!("{DATALOG_COMMAND}{}", s.descriptor.id),
                    t!(ws, L, "table-datalog-command", source = name),
                )
            })
            .collect()
    }

    fn run_command(&self, id: &str, mut ws: Workspace) {
        let Some(source) = id.strip_prefix(DATALOG_COMMAND) else {
            return;
        };
        let Some(descriptor) = ws
            .sources
            .open
            .peek()
            .iter()
            .find(|s| s.descriptor.id.as_str() == source)
            .map(|s| s.descriptor.clone())
        else {
            return;
        };
        let label = t!(
            ws,
            L,
            "table-datalog-title",
            source = descriptor.display_name.clone()
        );
        let node = graph_view(&descriptor, label);
        moonkale_ext_api::crash::spawn(async move {
            if let Err(e) = ws.open_node(node).await {
                ws.set_status(e.to_string());
            }
        });
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        ws.docs
            .views
            .read()
            .iter()
            .filter(|n| n.kind == NodeKind::Table)
            .map(|n| {
                PanelContribution::new(Self::panel_id(n.id), n.label.clone(), PanelHome::Main)
                    .closable(true)
                    .node(n.id)
            })
            .collect()
    }

    /// Its own format, above the code editors (Milestone 18 phase 2).
    fn claims(&self, node: &moonkale_core::Node) -> Option<u8> {
        (node.kind == NodeKind::Table).then_some(50)
    }

    fn preview(
        &self,
        panel_id: &str,
        ws: Workspace,
        _size: moonkale_ext_api::preview::PreviewSize,
    ) -> Option<Element> {
        let node = ws
            .linked_content(panel_id)
            .or_else(|| Self::node_of(panel_id))?;
        let results = ws.links.results.peek();
        let result = results.get(&node)?;
        let table = result.table.as_ref()?;
        let mut lines = vec![table
            .columns
            .iter()
            .take(6)
            .map(|c| moonkale_ext_api::preview::bounded_text(c))
            .collect::<Vec<_>>()
            .join(" | ")];
        for row in table.rows.iter().take(4) {
            lines.push(
                row.iter()
                    .take(6)
                    .map(|v| match v {
                        moonkale_core::Value::Text(s) => moonkale_ext_api::preview::bounded_text(s),
                        moonkale_core::Value::Int(n) => n.to_string(),
                        _ => "…".into(),
                    })
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
        }
        lines.push(format!("Σ {}", table.rows.len()));
        moonkale_ext_api::preview::text(&lines.join("\n"))
    }

    fn render(&self, panel_id: &str, ws: Workspace) -> Element {
        match Self::node_of(panel_id)
            .and_then(|id| ws.docs.views.read().iter().find(|n| n.id == id).cloned())
        {
            Some(node) => rsx! { TablePanel { ws, node } },
            None => rsx! { "unknown table panel {panel_id}" },
        }
    }

    fn on_panel_closed(&self, panel_id: &str, ws: Workspace) {
        if let Some(node) = Self::node_of(panel_id) {
            ws.close_node(node);
        }
    }
}
