//! Annotations as layers of the graph, and the list of a definition's
//! annotations (WP-19, ADR-0031).
//!
//! A source says what an annotation is in its node's properties
//! (`sophia_kind`, `status`, …). This module only groups, colours and words
//! them: a kind decides the layer, a status the colour, and the status is
//! always named too.

use dioxus::prelude::*;
use moonkale_core::{Direction, Node, NodeId, NodeKind, Query, Value};
use moonkale_ext_api::{t, Workspace};
use std::collections::BTreeSet;

use crate::L;

/// The graph layer an annotation is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Layer {
    Proofs,
    Checks,
    Tests,
    Other,
}

impl Layer {
    /// The layer's id in the engine.
    pub fn id(self) -> &'static str {
        match self {
            Layer::Proofs => "annotations-proofs",
            Layer::Checks => "annotations-checks",
            Layer::Tests => "annotations-tests",
            Layer::Other => "annotations-other",
        }
    }

    fn of(kind: &str) -> Layer {
        match kind {
            "proof" => Layer::Proofs,
            k if k.starts_with("proves:") => Layer::Proofs,
            "checked" | "check-failed" => Layer::Checks,
            "test-result" | "equivalent-tested" | "equivalent-test-failed" => Layer::Tests,
            _ => Layer::Other,
        }
    }
}

pub(crate) fn is_annotation(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Custom(k) if k == "Annotation")
}

fn text<'a>(node: &'a Node, key: &str) -> Option<&'a str> {
    match node.props.get(key) {
        Some(Value::Text(s)) => Some(s),
        _ => None,
    }
}

pub(crate) fn layer_of(node: &Node) -> Option<Layer> {
    is_annotation(node).then(|| Layer::of(text(node, "sophia_kind").unwrap_or_default()))
}

/// The theme token an annotation's node is coloured with; the view resolves
/// it. Only `checked` gets the colour of success.
pub(crate) fn color_of(node: &Node) -> Option<&'static str> {
    is_annotation(node).then(|| match text(node, "status") {
        Some("checked") => "var(--mk-good)",
        Some("tested") => "var(--mk-link)",
        Some("failed") => "var(--mk-danger)",
        Some("asserted") => "var(--mk-muted)",
        _ => "var(--mk-caution)",
    })
}

/// The name a `name:` node stands for.
fn name_of(node: &Node) -> Option<&str> {
    node.native_key.strip_prefix("name:")
}

/// The annotations of `selected`, out of its incoming neighbourhood `near`
/// and the annotations the view has `loaded`: those about it, and those about
/// an earlier version of one of its names.
fn list_of(selected: NodeId, near: &moonkale_core::QueryResult, loaded: &[Node]) -> Vec<Node> {
    let into = |kind: &str| -> BTreeSet<NodeId> {
        near.edges
            .iter()
            .filter(|e| {
                e.to == selected
                    && matches!(&e.kind, moonkale_core::EdgeKind::Custom(k) if k == kind)
            })
            .map(|e| e.from)
            .collect()
    };
    let (direct, naming) = (into("Annotates"), into("Names"));
    let names: BTreeSet<&str> = near
        .nodes
        .iter()
        .filter(|n| naming.contains(&n.id) || n.id == selected)
        .filter_map(name_of)
        .collect();
    let earlier = |n: &&Node| {
        text(n, "earlier_version_of").is_some_and(|of| of.split(", ").any(|o| names.contains(o)))
    };
    let mut out: Vec<Node> = near
        .nodes
        .iter()
        .filter(|n| is_annotation(n) && direct.contains(&n.id))
        .cloned()
        .collect();
    let have: BTreeSet<NodeId> = out.iter().map(|n| n.id).collect();
    out.extend(
        loaded
            .iter()
            .filter(|n| is_annotation(n) && !have.contains(&n.id))
            .filter(earlier)
            .cloned(),
    );
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

/// The lines of one annotation: kind and status, who, and about what.
fn lines(ws: Workspace, node: &Node) -> (String, Vec<String>) {
    let status = text(node, "status").unwrap_or("unknown");
    let status = match status {
        "checked" => t!(ws, L, "graph-annotation-checked").to_string(),
        "tested" => t!(ws, L, "graph-annotation-tested").to_string(),
        "asserted" => t!(ws, L, "graph-annotation-asserted").to_string(),
        "failed" => t!(ws, L, "graph-annotation-failed").to_string(),
        "unknown" => t!(ws, L, "graph-annotation-unknown").to_string(),
        // A word this view does not know is shown as it is stored.
        other => other.to_string(),
    };
    let head = format!(
        "{} · {status}",
        text(node, "sophia_kind").unwrap_or_default()
    );
    let mut out = Vec::new();
    if let Some(who) = text(node, "checker") {
        let who = match text(node, "checker_version") {
            Some(version) => format!("{who} {version}"),
            None => who.to_string(),
        };
        out.push(t!(ws, L, "graph-annotation-checker", who = who).to_string());
    }
    if let Some(who) = text(node, "asserted_by") {
        out.push(t!(ws, L, "graph-annotation-claimed-by", who = who.to_string()).to_string());
    }
    if node.props.get("superseded") == Some(&Value::Bool(true)) {
        out.push(match text(node, "earlier_version_of") {
            Some(name) => {
                t!(ws, L, "graph-annotation-earlier", name = name.to_string()).to_string()
            }
            None => t!(ws, L, "graph-annotation-earlier-unnamed").to_string(),
        });
    }
    if let Some(what) = text(node, "subjects") {
        out.push(t!(ws, L, "graph-annotation-about", what = what.to_string()).to_string());
    }
    (head, out)
}

/// The list beside the graph: what is claimed about the selected node.
#[component]
pub(crate) fn AnnotationList(
    ws: Workspace,
    selected: ReadSignal<Option<Node>>,
    loaded: ReadSignal<Vec<Node>>,
) -> Element {
    let near = use_resource(move || {
        let node = selected().filter(|n| n.source.as_str().starts_with("sophia:"));
        async move {
            let node = node?;
            let source = ws.source(&node.source)?;
            let query = Query::Neighbours {
                node: node.id,
                depth: 1,
                direction: Direction::In,
            };
            Some((node.id, source.query(query).await.ok()?))
        }
    });
    let near = near.read();
    let Some(Some((id, result))) = near.as_ref() else {
        return rsx! {};
    };
    // An answer about the node selected before is not this one's.
    if selected().map(|n| n.id) != Some(*id) {
        return rsx! {};
    }
    let list = list_of(*id, result, &loaded.read());
    if list.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "mk-graph-annotations", role: "region", aria_label: t!(ws, L, "graph-annotations"),
            div { class: "mk-graph-annotations-title", {t!(ws, L, "graph-annotations")} }
            for node in list {
                {
                    let (head, rest) = lines(ws, &node);
                    rsx! {
                        div { key: "{node.id}", class: "mk-graph-annotation", "data-status": text(&node, "status").unwrap_or("unknown"),
                            div { class: "mk-graph-annotation-head", "{head}" }
                            for line in rest {
                                div { class: "mk-graph-annotation-line", "{line}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_core::{Edge, EdgeKind, QueryResult, SourceId, Version};

    fn node(key: &str, kind: &str, props: &[(&str, &str)]) -> Node {
        let source = SourceId::new("sophia:t");
        Node {
            id: NodeId::derive(&source, key),
            source,
            kind: NodeKind::Custom(kind.into()),
            label: key.into(),
            native_key: key.into(),
            content: None,
            version: Version(0),
            props: props
                .iter()
                .map(|(k, v)| (k.to_string(), Value::Text(v.to_string())))
                .collect(),
        }
    }

    #[test]
    fn a_kind_has_its_layer_and_only_checked_looks_checked() {
        let of = |kind: &str, status: &str| {
            let n = node(
                "a",
                "Annotation",
                &[("sophia_kind", kind), ("status", status)],
            );
            (layer_of(&n).unwrap(), color_of(&n).unwrap())
        };
        assert_eq!(of("proof", "checked"), (Layer::Proofs, "var(--mk-good)"));
        assert_eq!(of("proves:memory", "asserted").0, Layer::Proofs);
        assert_eq!(of("check-failed", "failed").0, Layer::Checks);
        assert_eq!(of("equivalent-tested", "tested").0, Layer::Tests);
        assert_eq!(of("doc", "unknown"), (Layer::Other, "var(--mk-caution)"));
        for status in ["", "asserted", "tested", "failed", "stale", "Checked"] {
            assert_ne!(of("proof", status).1, "var(--mk-good)", "{status}");
        }
        assert_eq!(layer_of(&node("d", "Definition", &[])), None);
    }

    #[test]
    fn the_list_holds_the_annotations_of_the_node_and_of_its_earlier_versions() {
        let definition = node("d2", "Definition", &[]);
        let name = node("name:sample.add", "Name", &[]);
        let now = node("now", "Annotation", &[]);
        let old = node("old", "Annotation", &[("earlier_version_of", "sample.add")]);
        let other = node(
            "other",
            "Annotation",
            &[("earlier_version_of", "sample.adder")],
        );
        let edge = |from: &Node, kind: &str| Edge {
            source: from.source.clone(),
            from: from.id,
            to: definition.id,
            kind: EdgeKind::Custom(kind.into()),
            props: Default::default(),
        };
        let near = QueryResult {
            nodes: vec![name.clone(), now.clone()],
            edges: vec![edge(&name, "Names"), edge(&now, "Annotates")],
            ..Default::default()
        };
        let got = list_of(definition.id, &near, &[now.clone(), old, other]);
        let labels: Vec<&str> = got.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["now", "old"]);
    }
}
