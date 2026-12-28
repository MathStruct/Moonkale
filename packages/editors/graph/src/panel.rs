//! The Graph panel: toolbar, two stacked canvases (wgpu + label overlay),
//! popup, and the eval channel to the renderer module.

use crate::annotations::{self, Layer};
use crate::tier::{Choice, Measurement};
use crate::L;
use dioxus::document::{self, Eval};
use dioxus::prelude::*;
use moonkale_core::{Direction, Node, NodeKind, Query, SourceFamily, SourceId};
use moonkale_ext_api::{t, GraphRequest, Workspace};
use moonkale_graph_assets::{RENDER_JS, RENDER_WASM};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const PANEL_CSS: Asset = asset!("/assets/panel.css");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Whole,
    Local,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Filters {
    files: bool,
    symbols: bool,
    folders: bool,
    phantoms: bool,
}

#[derive(Serialize)]
struct OutNode<'a> {
    id: String,
    label: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
    kind: &'static str,
    key: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    layers: Vec<&'static str>,
}
#[derive(Serialize)]
struct OutLayer {
    id: &'static str,
    visible: bool,
}
#[derive(Serialize)]
struct OutEdge {
    a: usize,
    b: usize,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    layers: Vec<&'static str>,
}

/// What to draw for a database source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DbMode {
    /// Tables and properties; rel tables as edges.
    Schema,
    /// The stored nodes and relations (capped).
    Data,
    /// The last *Show in Graph* query from a table editor.
    Query,
}

/// Twelve distinguishable hues for node labels / relation names; a label
/// always maps to the same colour (hash), so the legend and the drawing agree.
const PALETTE: [&str; 12] = [
    "#f2a03d", "#4fb3e8", "#8ccf6a", "#e86b8a", "#b48cf0", "#f0d55a", "#4fd6c2", "#f07c4f",
    "#9ab7ff", "#d69bd6", "#a8d86b", "#ff9fb3",
];

fn label_color(label: &str) -> &'static str {
    let h = label
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33).wrapping_add(b as u32));
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

/// Nodes drawn at most. Barnes–Hut layout and label LOD (Milestone 6) keep
/// 100k usable; the index itself caps files at 5 000, so this only matters
/// for databases and synthetic graphs.
const GRAPH_LIMIT: usize = 100_000;

fn layer_name(ws: Workspace, layer: Layer) -> String {
    match layer {
        Layer::Proofs => t!(ws, L, "graph-layer-proofs").to_string(),
        Layer::Checks => t!(ws, L, "graph-layer-checks").to_string(),
        Layer::Tests => t!(ws, L, "graph-layer-tests").to_string(),
        Layer::Other => t!(ws, L, "graph-layer-other").to_string(),
    }
}

/// Sources the picker offers besides the index: databases and traces.
fn is_pickable(f: &SourceFamily) -> bool {
    matches!(f, SourceFamily::Graph | SourceFamily::Sql) || is_trace(f)
}

// Store-backed code has namespaces, names and definitions rather than Vertex nodes.
fn data_kinds(descriptor: &moonkale_core::SourceDescriptor) -> Option<Vec<NodeKind>> {
    if descriptor.id.as_str().starts_with("sophia:") {
        return None;
    }
    match descriptor.truth {
        moonkale_core::SourceTruth::Store => None,
        moonkale_core::SourceTruth::Files => Some(vec![NodeKind::Vertex]),
    }
}

/// In-memory graph sources that arrive from elsewhere: traces (Milestone 4)
/// and git history (Milestone 7). Pickable, auto-picked, file nodes open
/// by path.
fn is_trace(f: &SourceFamily) -> bool {
    matches!(f, SourceFamily::Custom(c) if c == "trace" || c == "git")
}

/// `v:<Label>:<table>:<offset>` → `Label` (see `sources-graph::ladybug`).
fn vertex_group(node: &Node) -> Option<&str> {
    node.native_key.strip_prefix("v:")?.split(':').next()
}
#[derive(Serialize)]
struct OutGraph<'a> {
    nodes: Vec<OutNode<'a>>,
    edges: Vec<OutEdge>,
    /// The annotation layers that have something in this graph.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    layers: Vec<OutLayer>,
}

/// The annotation layers of `nodes`, each with how many it holds, and the
/// ones switched off marked so.
fn annotation_layers<'a>(
    nodes: impl Iterator<Item = &'a Node>,
    hidden: &std::collections::BTreeSet<Layer>,
) -> (Vec<OutLayer>, Vec<(Layer, usize)>) {
    let mut found = std::collections::BTreeMap::new();
    for layer in nodes.filter_map(annotations::layer_of) {
        *found.entry(layer).or_insert(0) += 1;
    }
    let layers = found
        .keys()
        .map(|l| OutLayer {
            id: l.id(),
            visible: !hidden.contains(l),
        })
        .collect();
    (layers, found.into_iter().collect())
}

/// An edge of `from`'s annotation layer, if it is an annotation.
fn edge_layers(from: Option<&Node>) -> Vec<&'static str> {
    from.and_then(annotations::layer_of)
        .map(Layer::id)
        .into_iter()
        .collect()
}

fn database_graph(res: &moonkale_core::QueryResult) -> (OutGraph<'_>, Vec<(String, &'static str)>) {
    let idx: HashMap<_, _> = res
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i))
        .collect();
    // Vertices are coloured by their label (node table), relations
    // by their name; the schema keeps the kind colours.
    let mut groups: Vec<(String, &'static str)> = Vec::new();
    let out = OutGraph {
        layers: Vec::new(),
        nodes: res
            .nodes
            .iter()
            .map(|n| {
                let color = annotations::color_of(n).or(vertex_group(n).map(|g| {
                    let c = label_color(g);
                    if !groups.iter().any(|(l, _)| l == g) {
                        groups.push((g.to_string(), c));
                    }
                    c
                }));
                OutNode {
                    id: n.id.to_string(),
                    label: &n.label,
                    caption: n.props.get("coarse.members").map(ToString::to_string),
                    kind: kind_name(&n.kind),
                    key: &n.native_key,
                    color,
                    layers: annotations::layer_of(n)
                        .map(Layer::id)
                        .into_iter()
                        .collect(),
                }
            })
            .collect(),
        edges: res
            .edges
            .iter()
            .filter_map(|e| {
                let color = match &e.kind {
                    moonkale_core::EdgeKind::Custom(name) => Some(label_color(name)),
                    _ => None,
                };
                let a = *idx.get(&e.from)?;
                Some(OutEdge {
                    a,
                    b: *idx.get(&e.to)?,
                    kind: edge_name(&e.kind),
                    color,
                    layers: edge_layers(res.nodes.get(a)),
                })
            })
            .collect(),
    };
    groups.sort();
    (out, groups)
}

// Eval::send first builds a serde_json::Value. Keep the graph as one string
// through that bridge: no per-node Value trees or giant JavaScript object literal,
// and the wasm parser consumes it directly without JSON.stringify in the view.
fn serialize_graph_json<S: serde::Serializer>(
    graph: &OutGraph<'_>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let json = serde_json::to_string(graph).map_err(serde::ser::Error::custom)?;
    serializer.serialize_str(&json)
}

struct PendingDatabaseLoad {
    source: std::sync::Arc<dyn moonkale_core::Source>,
    epoch: u64,
    generation: u64,
    query: Query,
}

impl PendingDatabaseLoad {
    fn matches(
        &self,
        source: &std::sync::Arc<dyn moonkale_core::Source>,
        epoch: u64,
        generation: u64,
        query: &Query,
    ) -> bool {
        std::sync::Arc::ptr_eq(&self.source, source)
            && self.epoch == epoch
            && self.generation == generation
            && match (&self.query, query) {
                (
                    Query::All {
                        limit: a,
                        kinds: ak,
                    },
                    Query::All {
                        limit: b,
                        kinds: bk,
                    },
                ) => a == b && ak == bk,
                (
                    Query::Text {
                        dialect: a,
                        text: at,
                    },
                    Query::Text {
                        dialect: b,
                        text: bt,
                    },
                ) => a == b && at == bt,
                _ => false,
            }
    }
}

fn sent_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0.0
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ToJs<'a> {
    SetGraph {
        #[serde(serialize_with = "serialize_graph_json")]
        graph: OutGraph<'a>,
        /// Lay out from scratch instead of keeping known nodes' positions
        /// (a Local neighbourhood, Prompt26).
        fresh: bool,
        sent_ms: f64,
    },
    /// Put the current view aside / bring it back (the Whole view while
    /// Local is shown).
    Stash {
        name: &'a str,
    },
    Unstash {
        name: &'a str,
    },
    Fit,
    Relayout,
    /// `"2d"` | `"3d"` (Milestone 8).
    SetMode {
        mode: &'a str,
    },
    Destroy,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum FromJs {
    Loaded,
    CameraVisit {
        state: [f32; 7],
    },
    OpenBeside {
        id: String,
    },
    ToggleLocal,
    GraphCounts {
        nodes: usize,
        edges: usize,
    },
    EgraphError {
        message: String,
    },
    EgraphLoaded {
        classes: Vec<(String, String)>,
    },
    LoadProfile {
        stringify_ms: f64,
        handoff_ms: f64,
        engine: Vec<f64>,
    },
    Ready {
        backend: String,
    },
    Error {
        message: String,
    },
    Hover {
        id: Option<String>,
        label: Option<String>,
        #[serde(rename = "nodeKind")]
        node_kind: Option<String>,
        key: Option<String>,
        x: Option<f32>,
        y: Option<f32>,
    },
    Click {
        id: String,
    },
    Dblclick {
        id: String,
        #[serde(default)]
        new_group: bool,
    },
    /// The engine's selection (spec 031, stage 10) — announced through
    /// the aria-live line.
    Select {
        nodes: Vec<String>,
        edges: Vec<String>,
    },
    /// A host projection updates accessibility without feeding back into links.
    SelectionSynced {
        nodes: Vec<String>,
        edges: Vec<String>,
    },
    /// The keyboard focus moved (spec 031, stage 10): announced too.
    Focus {
        id: String,
    },
    Settled,
}

fn kind_name(k: &NodeKind) -> &'static str {
    match k {
        NodeKind::File => "file",
        NodeKind::Directory => "directory",
        NodeKind::Page => "page",
        k if k.is_definition() || matches!(&k, NodeKind::Custom(name) if name == "rust:Impl") => {
            "symbol"
        }
        NodeKind::Table => "table",
        NodeKind::Database => "database",
        NodeKind::Column => "column",
        NodeKind::Vertex => "vertex",
        _ => "other",
    }
}

fn edge_name(k: &moonkale_core::EdgeKind) -> &'static str {
    use moonkale_core::EdgeKind as E;
    match k {
        E::Links => "links",
        E::Defines => "defines",
        E::Contains => "contains",
        E::References => "references",
        E::Custom(_) => "custom",
        _ => "other",
    }
}

const SCRIPT: &str = r#"
// Handshake: messages sent before the host awaits are lost, so wait for
// the host's first message before sending anything.
await dioxus.recv();
const canvas = document.getElementById(ID + "-gl");
const overlay = document.getElementById(ID + "-ov");
if (!canvas || !overlay) { return; }
// Load the module first (proves the assets are served), then check for a
// GPU API: without one, wgpu's create() would hang instead of failing.
const failed = async (message) => {
    dioxus.send({ kind: "error", message });
    // A finished eval drops unread messages: wait for destroy instead of returning.
    for (;;) { const m = await dioxus.recv(); if (m.kind === "destroy") return; }
};
let mod;
try {
    // Absolute URLs: an eval has no script origin, so a relative import()
    // resolves against about:blank in the Android WebView (P-088).
    const abs = (u) => new URL(u, document.baseURI || location.href).href;
    mod = await import(abs(JS_URL));
    await mod.default({ module_or_path: abs(WASM_URL) });
    dioxus.send({ kind: "loaded" });
} catch (e) {
    return failed("could not load the renderer module: " + String(e && e.message ? e.message : e));
}
const probe = document.createElement("canvas");
const probeGl = probe.getContext("webgl2");
if (!probeGl && !navigator.gpu) {
    return failed("this browser/webview offers neither WebGPU nor WebGL2");
}
// Don't keep a second GL context alive just for the probe.
try { probeGl && probeGl.getExtension("WEBGL_lose_context")?.loseContext(); } catch (_) {}
let view;
let newGroup = false;
let keyboardSteer = false;
let focusedNode = null;
overlay.addEventListener("pointerdown", e => { keyboardSteer = false; newGroup = e.altKey || e.ctrlKey || e.metaKey; }, true);
overlay.addEventListener("keydown", e => {
    if (e.key !== "Enter" || e.isComposing || e.ctrlKey || e.metaKey) return;
    newGroup = e.altKey; keyboardSteer = true;
    if (e.altKey && focusedNode) { e.preventDefault(); e.stopImmediatePropagation(); dioxus.send({kind:"dblclick", id:focusedNode, new_group:true}); keyboardSteer = false; }
}, true);
try {
    const timeout = new Promise((_, rej) => setTimeout(() => rej(new Error("renderer did not start within 15s")), 15000));
    // Android WebViews advertise WebGPU but hang on device creation: ask for WebGL2 there (P-089).
    const prefer = /\bAndroid\b/.test(navigator.userAgent) && /\bwv\b/.test(navigator.userAgent) ? "gl" : null;
    view = await Promise.race([mod.create(canvas, overlay, (ev) => {
        if (ev.kind === "focus") focusedNode = ev.id;
        if (ev.kind === "click" && keyboardSteer) { ev.kind = "dblclick"; keyboardSteer = false; }
        if (ev.kind === "dblclick") ev.new_group = newGroup;
        dioxus.send(ev);
    }, prefer), timeout]);
} catch (e) {
    return failed(String(e && e.message ? e.message : e));
}
const host = canvas.parentElement;
const visit = () => dioxus.send({kind:"cameraVisit",state:Array.from(view.navigation_camera_state())});
let cameraTimer;
const beginVisit = () => { if (!cameraTimer) visit(); };
const endVisit = () => { clearTimeout(cameraTimer); cameraTimer = setTimeout(() => { cameraTimer = null; visit(); }, 180); };
overlay.addEventListener("pointerdown", beginVisit, true);
overlay.addEventListener("pointerup", endVisit);
overlay.addEventListener("wheel", () => { beginVisit(); endVisit(); }, {passive:true,capture:true});
overlay.addEventListener("keydown", e => {
    if (document.documentElement.dataset.keymap === "left-hand" && !e.ctrlKey && !e.metaKey && !e.altKey && ["w","a","s","d","q","e","f"].includes(e.key.toLowerCase())) { beginVisit(); endVisit(); }
}, true);
overlay.addEventListener("keydown", e => {
    if (!e.isComposing && !e.ctrlKey && !e.metaKey && !e.altKey && document.documentElement.dataset.keymap === "left-hand" && e.key.toLowerCase() === "g") {
        e.preventDefault(); e.stopPropagation(); dioxus.send({kind:"toggleLocal"});
    }
});
window.moonkaleRestoreCamera = ([id, state]) => {
    const target = window.moonkale?.graphViews?.[id];
    if (target) { target.restore_camera(new Float32Array(state)); document.getElementById(id + "-ov")?.focus(); }
};
const ro = new ResizeObserver(() => {
    const r = host.getBoundingClientRect();
    if (r.width > 0 && r.height > 0) view.resize(r.width, r.height, window.devicePixelRatio || 1);
});
ro.observe(host);
window.moonkale = window.moonkale || {};
(window.moonkale.graphViews = window.moonkale.graphViews || {})[ID] = view;
// Spec 030: the background and label colours follow the theme's tokens.
const retheme = () => {
    const css = getComputedStyle(host);
    const v = (n) => css.getPropertyValue(n).trim();
    try { view.set_theme(v("--mk-graph-bg"), v("--mk-graph-label"), v("--mk-graph-label-hover")); } catch (_) {}
    // Node colours named by a token are part of the graph's JSON.
    if (lastGraph && themed(lastGraph) !== lastGraph) { try { view.set_graph(themed(lastGraph)); } catch (_) {} }
};
// `"color":"var(--mk-x)"` in the graph's JSON, as the theme has it now. A
// label cannot match: its quotes are escaped.
// The graph of the view is kept only while it has such a colour, else null.
let lastGraph = null;
const stashedGraphs = {};
const themed = (graph) => graph.replace(/"color":"var\((--mk-[a-z-]+)\)"/g, (_, name) => `"color":"${getComputedStyle(host).getPropertyValue(name).trim()}"`);
retheme();
const themeObserver = new MutationObserver(retheme);
themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
const scheme = window.matchMedia ? window.matchMedia("(prefers-color-scheme: light)") : null;
scheme && scheme.addEventListener && scheme.addEventListener("change", retheme);
window.addEventListener("moonkale-theme", retheme);
// Tear the GL context down before the page goes away (window close, reload):
// the NVIDIA EGL driver crashes WebKit's web process when it exits with a
// live WebGL context (P-061). Only helps on graceful unloads.
const unload = () => {
    clearTimeout(cameraTimer);
    themeObserver.disconnect();
    window.removeEventListener("moonkale-theme", retheme);
    try { view.destroy(); } catch (_) {}
    try { const gl = canvas.getContext("webgl2") || canvas.getContext("webgl"); gl && gl.getExtension("WEBGL_lose_context")?.loseContext(); } catch (_) {}
};
window.addEventListener("pagehide", unload, { once: true });
COARSE_SCRIPT
let loadSerial = 0;
let pendingCamera = null;
let linkedSelection = null;
for (;;) {
    const msg = await dioxus.recv();
    if (msg.kind === "setGraph") {
        coarseGraph = null;
        coarseExpanded = null;
        const serial = ++loadSerial;
        const received = Date.now();
        const start = performance.now();
        lastGraph = msg.graph.includes('"color":"var(--mk-') ? msg.graph : null;
        const g = themed(msg.graph);
        const stringify_ms = performance.now() - start;
        const handoff_ms = msg.sent_ms ? received - msg.sent_ms : 0;
        if (msg.fresh) view.set_graph_fresh(g); else view.set_graph(g);
        if (linkedSelection !== null) view.select_nodes(JSON.stringify(linkedSelection));
        dioxus.send({kind:"selectionSynced", ...JSON.parse(view.selection_state())});
        if (pendingCamera && view.node_count() > 0) { view.restore_camera(new Float32Array(pendingCamera)); pendingCamera = null; }
        requestAnimationFrame(() => requestAnimationFrame(() => { if (serial === loadSerial) dioxus.send({kind:"loadProfile", stringify_ms, handoff_ms, engine: Array.from(view.load_stats())}); }));
    }
    else if (msg.kind === "restoreCamera") { pendingCamera = msg.state; if (view.node_count() > 0) { view.restore_camera(new Float32Array(pendingCamera)); pendingCamera = null; } }
    else if (msg.kind === "selectLinked") { linkedSelection = msg.nodes; view.select_nodes(JSON.stringify(linkedSelection)); if (msg.fit) view.focus(JSON.stringify(linkedSelection)); dioxus.send({kind:"selectionSynced", ...JSON.parse(view.selection_state())}); }
    else if (msg.kind === "coarseBase") { coarseGraph = JSON.parse(msg.graph); }
    else if (msg.kind === "coarseExpand") {
        try { coarseExpand(msg.id, JSON.parse(msg.graph)); } catch (_) { dioxus.send({kind:"error",message:msg.error}); }
    }
    else if (msg.kind === "coarseCollapse") { coarseCollapse(); }
    else if (msg.kind === "setEgraph") {
        try {
            view.set_egraph(msg.graph);
            lastGraph = null;
            dioxus.send({kind:"egraphLoaded", classes:JSON.parse(view.eclass_state())});
            dioxus.send({kind:"graphCounts", nodes:view.node_count(), edges:view.edge_count()});
        } catch (_) { dioxus.send({kind:"egraphError", message:msg.error}); }
    }
    else if (msg.kind === "collapseEclass") {
        try {
            view.collapse_eclass(msg.id, msg.collapsed);
            dioxus.send({kind:"graphCounts", nodes:view.node_count(), edges:view.edge_count()});
        } catch (_) {} // A stale control during a graph replacement is harmless.
    }
    else if (msg.kind === "provenance") view.set_layer_visibility("provenance", msg.visible);
    else if (msg.kind === "layerVisibility") {
        view.set_layer_visibility(msg.id, msg.visible);
        // Kept, so that a change of theme does not bring a hidden layer back.
        if (lastGraph) lastGraph = lastGraph.split(`{"id":"${msg.id}","visible":${!msg.visible}}`).join(`{"id":"${msg.id}","visible":${msg.visible}}`);
    }
    else if (msg.kind === "stash") { view.stash(msg.name); stashedGraphs[msg.name] = lastGraph; }
    else if (msg.kind === "unstash") { if (view.unstash(msg.name)) { lastGraph = stashedGraphs[msg.name] || null; delete stashedGraphs[msg.name]; if (lastGraph) view.set_graph(themed(lastGraph)); } }
    else if (msg.kind === "fit") view.fit();
    else if (msg.kind === "relayout") view.relayout();
    else if (msg.kind === "setMode") view.set_mode(msg.mode);
    else if (msg.kind === "destroy") { clearTimeout(cameraTimer); ro.disconnect(); themeObserver.disconnect(); window.removeEventListener("moonkale-theme", retheme); scheme && scheme.removeEventListener && scheme.removeEventListener("change", retheme); view.destroy(); if (window.moonkale.graphViews[ID] === view) delete window.moonkale.graphViews[ID]; break; }
}
"#;

#[component]
pub fn GraphPanel(ws: Workspace, panel_id: String) -> Element {
    let grouped = panel_id != "graph";
    let panel = use_hook(|| panel_id.clone());
    // Deterministic: the page is server-rendered first and hydration keeps the
    // server's element ids, so anything random here would never match (P-034).
    // One graph panel per window/tab, so a constant is enough.
    let id = use_hook(|| {
        if grouped {
            format!(
                "mk-graph-panel-{}",
                panel_id.strip_prefix("graph:").unwrap_or(&panel_id)
            )
        } else {
            "mk-graph-panel".to_string()
        }
    });
    let mut eval: Signal<Option<Eval>> = use_signal(|| None);
    let mut egraph_mode = use_signal(|| false);
    let mut eclasses: Signal<Vec<(String, String)>> = use_signal(Vec::new);
    let mut eclass = use_signal(String::new);
    let mut provenance = use_signal(|| true);
    // Annotation layers switched off, and how many each holds now.
    let mut hidden_layers = use_signal(std::collections::BTreeSet::<Layer>::new);
    let mut annotation_counts = use_signal(Vec::<(Layer, usize)>::new);
    let mut backend = use_signal(|| None::<String>);
    let mut loaded = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut mode = use_signal(|| if grouped { Mode::Local } else { Mode::Whole });
    moonkale_ext_api::crash::use_effect(move || {
        if matches!(
            ws.shell.commands.read().1,
            Some(moonkale_ext_api::Command::ToggleGraphScope)
        ) {
            let next = if *mode.peek() == Mode::Whole {
                Mode::Local
            } else {
                Mode::Whole
            };
            mode.set(next);
        }
    });
    let mut filters = use_signal(|| Filters {
        files: true,
        symbols: true,
        folders: false,
        phantoms: true,
    });
    let mut hover: Signal<Option<FromJs>> = use_signal(|| None);
    // The selection and the keyboard focus, for the aria-live line
    // (spec 031, stage 10): a canvas graph is invisible to screen
    // readers — the events the engine already carries become text.
    let mut selected: Signal<(Vec<String>, Vec<String>)> = use_signal(|| (Vec::new(), Vec::new()));
    let mut focused: Signal<Option<String>> = use_signal(|| None);
    // What to draw: the index (default), a database's schema, or the last
    // "Show in Graph" query. `None` = index.
    let mut picked: Signal<Option<SourceId>> = use_signal(|| None);
    let mut db_mode = use_signal(|| DbMode::Data);
    // Labels drawn in the current database view, for the legend.
    let mut legend: Signal<Vec<(String, &'static str)>> = use_signal(Vec::new);
    let mut seen_request: Signal<Option<GraphRequest>> = use_signal(|| None);
    let mut counts = use_signal(|| (0usize, 0usize, false));
    // The node the Local view is drawn around; `None` while Whole is shown.
    // Entering Local stashes the Whole view in the renderer, a new centre is
    // laid out from scratch, leaving Local brings the Whole view back as it
    // was (Prompt26).
    let mut local_center: Signal<Option<moonkale_core::NodeId>> = use_signal(|| None);
    // Nodes currently shown, by id string, so events can be resolved back to model nodes.
    let mut shown: Signal<HashMap<String, Node>> = use_signal(HashMap::new);
    let mut tier_cache: Signal<HashMap<SourceId, Measurement>> = use_signal(HashMap::new);
    let mut tier_choices: Signal<HashMap<SourceId, Choice>> = use_signal(HashMap::new);
    let mut tier_reload = use_signal(|| 0_u64);
    // Only the code-graph choice, not every settings change: the workspace
    // settings load right after a folder opens, and a reload then would
    // replace the graph the user (or a test) is already looking at.
    let code_graph = use_memo(move || ws.settings.resolved.read().code_graph);
    moonkale_ext_api::crash::use_effect(move || {
        let _source = code_graph();
        tier_cache.write().clear();
    });
    let mut tier_info: Signal<Option<Measurement>> = use_signal(|| None);
    let mut region_sources: Signal<HashMap<String, std::sync::Arc<dyn moonkale_core::Source>>> =
        use_signal(HashMap::new);
    let mut region_expanded = use_signal(|| false);
    let mut load_gen: Signal<u64> = use_signal(|| 0);

    // Mount the renderer from the host element's `onmounted` event (an event
    // handler, not an effect: nothing here re-runs or drops the eval later).
    let mount = {
        let id = id.clone();
        let panel = panel.clone();
        move |_| {
            if eval.peek().is_some() {
                return;
            }
            let script = SCRIPT
                .replace("COARSE_SCRIPT", include_str!("coarse.js"))
                .replace("ID", &serde_json::to_string(&id).unwrap())
                .replace(
                    "JS_URL",
                    &serde_json::to_string(&RENDER_JS.to_string()).unwrap(),
                )
                .replace(
                    "WASM_URL",
                    &serde_json::to_string(&RENDER_WASM.to_string()).unwrap(),
                );
            let ev = document::eval(&script);
            let mut rx = ev;
            let id = id.clone();
            let panel = panel.clone();
            moonkale_ext_api::crash::spawn(async move {
                loop {
                    match rx.recv::<FromJs>().await {
                        Ok(FromJs::LoadProfile {
                            stringify_ms,
                            handoff_ms,
                            engine,
                        }) => {
                            #[cfg(not(target_arch = "wasm32"))]
                            if std::env::var_os("MOONKALE_GRAPH_PROFILE").is_some() {
                                eprintln!("graph profile: handoff_ms={handoff_ms} stringify_ms={stringify_ms} engine_ms={engine:?}");
                            }
                            let _ = (stringify_ms, handoff_ms, engine);
                        }
                        Ok(FromJs::GraphCounts { nodes, edges }) => {
                            counts.set((nodes, edges, false))
                        }
                        Ok(FromJs::EgraphError { message }) => {
                            let mut ws = ws;
                            ws.set_status(message);
                            eclasses.write().clear();
                            egraph_mode.set(false);
                        }
                        Ok(FromJs::EgraphLoaded { classes }) => {
                            eclass.set(classes.first().map(|c| c.0.clone()).unwrap_or_default());
                            eclasses.set(classes);
                            error.set(None);
                        }
                        Ok(FromJs::CameraVisit { state }) => {
                            ws.visit_camera(&id, state);
                            let mut ws = ws;
                            ws.links.views.with_mut(|views| {
                                if let Some(view) = views.get_mut(&panel) {
                                    view.camera = Some(state);
                                }
                            });
                        }
                        Ok(FromJs::ToggleLocal) => {
                            let next = if mode() == Mode::Whole {
                                Mode::Local
                            } else {
                                Mode::Whole
                            };
                            mode.set(next);
                        }
                        Ok(FromJs::OpenBeside { id }) => {
                            if let Some(node) = shown.peek().get(&id).cloned() {
                                moonkale_ext_api::crash::spawn(open_beside(ws, node));
                            }
                        }
                        Ok(FromJs::Loaded) => loaded.set(true),
                        Ok(FromJs::Ready { backend: b }) => {
                            backend.set(Some(b));
                            if let Some(state) =
                                ws.links.views.peek().get(&panel).and_then(|v| v.camera)
                            {
                                let _ = ev.send(
                                    serde_json::json!({"kind":"restoreCamera", "state":state}),
                                );
                            }
                        }
                        Ok(FromJs::Error { message }) => {
                            region_expanded.set(false);
                            error.set(Some(message));
                        }
                        Ok(h @ FromJs::Hover { .. }) => hover.set(Some(h)),
                        Ok(FromJs::Dblclick { id, new_group }) => {
                            let node = shown.peek().get(&id).cloned();
                            if node.is_none() && grouped {
                                if let Some(subject) = ws.link_subject(&panel) {
                                    if new_group {
                                        if let Some(owner) = ws.open_node_by_id(subject.node) {
                                            let id = id.clone();
                                            moonkale_ext_api::crash::spawn(async move {
                                                if let Ok(group) = ws.open_with_context(owner).await
                                                {
                                                    ws.steer_linked_selection(
                                                        &format!("graph:{group}"),
                                                        vec![id],
                                                    );
                                                }
                                            });
                                        }
                                    } else {
                                        ws.steer_linked_selection(&panel, vec![id.clone()]);
                                        if let Some(lead) = ws.panel_group(&panel).and_then(|g| {
                                            g.members
                                                .into_iter()
                                                .find(|(_, r, _)| {
                                                    *r == moonkale_ext_api::links::Role::Lead
                                                })
                                                .map(|(p, _, _)| p)
                                        }) {
                                            let mut ws = ws;
                                            ws.show_panel(&lead);
                                        }
                                    }
                                }
                            }
                            if let Some(node) = node {
                                if new_group {
                                    moonkale_ext_api::crash::spawn(async move {
                                        let _ = ws.open_with_context(node).await;
                                    });
                                    continue;
                                }
                                let expandable = matches!(node.props.get("coarse.members"), Some(moonkale_core::Value::Int(n)) if *n > 0);
                                if expandable && !region_expanded() {
                                    let source = region_sources.peek().get(&id).cloned();
                                    if let Some(source) = source {
                                        let generation = *load_gen.peek();
                                        region_expanded.set(true);
                                        error.set(None);
                                        moonkale_ext_api::crash::spawn(async move {
                                            let result = source
                                                .query(Query::Coarse {
                                                    level: 1,
                                                    region: Some(node.id),
                                                })
                                                .await;
                                            if *load_gen.peek() != generation {
                                                return;
                                            }
                                            match result {
                                                Ok(result) => {
                                                    let (graph, _) = database_graph(&result);
                                                    let graph = serde_json::to_string(&graph)
                                                        .unwrap_or_default();
                                                    let _ = ev.send(serde_json::json!({"kind":"coarseExpand","id":id,"graph":graph,"error":t!(ws, L, "graph-coarse-error")}));
                                                    shown.write().extend(
                                                        result
                                                            .nodes
                                                            .into_iter()
                                                            .map(|n| (n.id.to_string(), n)),
                                                    );
                                                }
                                                Err(e) => {
                                                    region_expanded.set(false);
                                                    error.set(Some(e.to_string()));
                                                }
                                            }
                                        });
                                    }
                                } else if !expandable {
                                    let panel = panel.clone();
                                    moonkale_ext_api::crash::spawn(async move {
                                        if grouped {
                                            let _ = ws.steer_linked(&panel, node).await;
                                        } else {
                                            open_node(ws, node).await;
                                        }
                                    });
                                }
                            }
                        }
                        Ok(FromJs::SelectionSynced { nodes, edges }) => {
                            selected.set((nodes, edges))
                        }
                        Ok(FromJs::Select { nodes, edges }) => {
                            ws.select_linked(&panel, nodes.clone());
                            selected.set((nodes, edges));
                        }
                        Ok(FromJs::Focus { id }) => focused.set(Some(id)),
                        Ok(FromJs::Click { .. }) | Ok(FromJs::Settled) => {}
                        Err(dioxus::document::EvalError::Serialization(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            // The JS side waits for this before it talks (see SCRIPT).
            let _ = ev.send(serde_json::json!({ "kind": "init" }));
            eval.set(Some(ev));
        }
    };

    // Memoize the actual selection, rather than subscribing every view to all
    // groups. A new agent group must never clear the person's own selection.
    let linked_selection = use_memo({
        let panel = panel.clone();
        move || {
            if grouped {
                ws.link_subject(&panel).map(|subject| subject.selection)
            } else {
                None
            }
        }
    });
    moonkale_ext_api::crash::use_effect({
        let panel = panel.clone();
        move || {
            if let (Some(ev), Some(nodes)) = (*eval.read(), linked_selection.read().clone()) {
                let _ = ev.send(serde_json::json!({"kind":"selectLinked","nodes":nodes,"fit":panel.starts_with("graph:agent:")}));
            }
        }
    });

    // Tear the renderer down when the panel unmounts (dock/undock remounts it).
    use_drop(move || {
        if let Some(ev) = eval.peek().as_ref() {
            let _ = ev.send(ToJs::Destroy);
        }
    });

    // A graph database that was just opened is what the user wants to see:
    // switch the picker to it (the picker still offers the index).
    let mut cache_health: Signal<HashMap<SourceId, String>> = use_signal(HashMap::new);
    let mut seen_graph_sources: Signal<Vec<SourceId>> = use_signal(Vec::new);
    let mut pending_db: Signal<Option<PendingDatabaseLoad>> = use_signal(|| None);
    moonkale_ext_api::crash::use_effect(move || {
        if grouped {
            return;
        }
        let graph_ids: Vec<SourceId> = ws
            .sources
            .open
            .read()
            .iter()
            .filter(|s| {
                (s.descriptor.family == SourceFamily::Graph
                    && !(s.descriptor.truth == moonkale_core::SourceTruth::Files
                        && s.descriptor.id.as_str().starts_with("sophia:")))
                    || is_trace(&s.descriptor.family)
            })
            .map(|s| s.descriptor.id.clone())
            .collect();
        let new = graph_ids
            .iter()
            .find(|id| !seen_graph_sources.peek().contains(id))
            .cloned();
        if let Some(id) = new {
            picked.set(Some(id));
            db_mode.set(DbMode::Data);
        }
        if *seen_graph_sources.peek() != graph_ids {
            seen_graph_sources.set(graph_ids);
        }
    });

    // A new "Show in Graph" request switches the picker to that query.
    moonkale_ext_api::crash::use_effect(move || {
        if grouped {
            return;
        }
        let req = ws.docs.graph_request.read().clone();
        if req.is_some() && req != *seen_request.peek() {
            seen_request.set(req.clone());
            picked.set(req.map(|r| r.source));
            db_mode.set(DbMode::Query);
        }
    });

    // Selection belongs to the view; only a subject-node change reloads topology.
    let subject_node = use_memo({
        let panel = panel.clone();
        move || ws.link_subject(&panel).map(|subject| subject.node)
    });
    // (Re)load the graph whenever its inputs change.
    moonkale_ext_api::crash::use_effect(move || {
        if egraph_mode() {
            return;
        }
        // Every open folder's index goes into one graph (spec 020: two
        // repositories, two vaults to merge); the picker narrows to one.
        let indices: Vec<_> = ws
            .sources
            .open
            .read()
            .iter()
            .filter(|s| s.descriptor.family == SourceFamily::Index)
            .cloned()
            .collect();
        let force_memory = code_graph() == moonkale_ext_api::settings::CodeGraphSource::InMemory;
        let m = mode();
        let f = filters();
        let active = subject_node();
        let epoch = *ws.sources.graph_epoch.read();
        let _reload = tier_reload();
        let choices = tier_choices.read().clone();
        let picked_id = picked();
        let dbm = db_mode();
        let request = if dbm == DbMode::Query {
            ws.docs.graph_request.read().clone()
        } else {
            None
        };
        let Some(ev) = *eval.read() else {
            return;
        };
        if grouped {
            if let Some(subject) = active {
                if let Some(result) = ws.links.results.read().get(&subject) {
                    let (graph, _) = database_graph(result);
                    counts.set((graph.nodes.len(), graph.edges.len(), false));
                    shown.set(
                        result
                            .nodes
                            .iter()
                            .map(|n| (n.id.to_string(), n.clone()))
                            .collect(),
                    );
                    let _ = ev.send(ToJs::SetGraph {
                        graph,
                        fresh: *local_center.peek() != Some(subject),
                        sent_ms: sent_ms(),
                    });
                    local_center.set(Some(subject));
                    return;
                }
                if let Some(doc) = ws.document(subject) {
                    let doc = doc.read();
                    if doc
                        .node
                        .native_key
                        .ends_with(moonkale_ext_api::flow::Flow::EXTENSION)
                    {
                        if let Ok(flow) = moonkale_ext_api::flow::Flow::parse(&doc.text) {
                            let nodes = flow.blocks.iter().map(|b| serde_json::json!({"id":b.id,"label":b.kind,"kind":"block"})).collect::<Vec<_>>();
                            let slots: HashMap<_, _> = flow
                                .blocks
                                .iter()
                                .enumerate()
                                .map(|(i, b)| (b.id.as_str(), i))
                                .collect();
                            let edges = flow.wires.iter().filter_map(|w| Some(serde_json::json!({"a":slots.get(w.from_block.as_str())?,"b":slots.get(w.to_block.as_str())?,"kind":"wire"}))).collect::<Vec<_>>();
                            counts.set((nodes.len(), edges.len(), false));
                            let graph =
                                serde_json::json!({"nodes":nodes,"edges":edges}).to_string();
                            let _ = ev.send(
                                serde_json::json!({"kind":"setGraph","graph":graph,"fresh":false}),
                            );
                            return;
                        }
                    }
                }
            }
        }
        // Loads are async and may finish out of order (a remote index reply
        // after a local trace); only the newest load may publish.
        let gen = *load_gen.peek() + 1;
        let picked_index = picked_id
            .as_ref()
            .and_then(|pid| indices.iter().find(|s| &s.descriptor.id == pid).cloned());
        // A database source: draw its schema (or the requested query's result).
        // A folder's index is drawn this way too while a query on it is shown.
        let index_queried = request
            .as_ref()
            .is_some_and(|r| picked_id.as_ref() == Some(&r.source));
        if let Some(pid) = picked_id
            .clone()
            .filter(|_| picked_index.is_none() || index_queried)
        {
            let Some(handle) = ws
                .sources
                .open
                .read()
                .iter()
                .find(|s| s.descriptor.id == pid)
                .cloned()
            else {
                load_gen.set(gen);
                counts.set((0, 0, false));
                return;
            };
            let query = match (&request, dbm) {
                (Some(r), DbMode::Query) if r.source == pid => Query::Text {
                    dialect: r.dialect.clone(),
                    text: r.text.clone(),
                },
                (_, DbMode::Data) => Query::All {
                    limit: GRAPH_LIMIT,
                    kinds: data_kinds(&handle.descriptor),
                },
                _ => Query::All {
                    limit: GRAPH_LIMIT,
                    kinds: None,
                },
            };
            // Opening a source can notify the panel more than once. Reuse an
            // identical current read while it is pending; a real epoch/query/
            // source change still supersedes it, as does navigating away.
            if pending_db
                .peek()
                .as_ref()
                .is_some_and(|p| p.matches(&handle.source, epoch, *load_gen.peek(), &query))
            {
                #[cfg(not(target_arch = "wasm32"))]
                if std::env::var_os("MOONKALE_GRAPH_PROFILE").is_some() {
                    eprintln!("graph profile: coalesced pending read");
                }
                return;
            }
            load_gen.set(gen);
            pending_db.set(Some(PendingDatabaseLoad {
                source: handle.source.clone(),
                epoch,
                generation: gen,
                query: query.clone(),
            }));
            moonkale_ext_api::crash::spawn(async move {
                let profile_start = sent_ms();
                let whole = matches!(query, Query::All { .. });
                let choice = choices.get(&pid).copied().unwrap_or(Choice::Auto);
                let cached = if whole {
                    tier_cache.peek().get(&pid).copied()
                } else {
                    None
                };
                let res =
                    match crate::tier::load(handle.source.as_ref(), query, choice, cached).await {
                        Ok((r, measurement)) => {
                            if *load_gen.peek() != gen {
                                return;
                            }
                            if whole {
                                tier_cache.write().insert(pid.clone(), measurement);
                            }
                            tier_info.set(Some(measurement));
                            r
                        }
                        Err(e) => {
                            if *load_gen.peek() == gen {
                                pending_db.set(None);
                                error.set(Some(e.to_string()));
                            }
                            return;
                        }
                    };
                if *load_gen.peek() != gen {
                    return;
                }
                pending_db.set(None);
                error.set(None);
                let query_ms = sent_ms() - profile_start;
                let (mut out, groups) = database_graph(&res);
                let (layers, counted) = annotation_layers(res.nodes.iter(), &hidden_layers.peek());
                out.layers = layers;
                annotation_counts.set(counted);
                let payload_ms = sent_ms() - profile_start - query_ms;
                legend.set(groups);
                counts.set((out.nodes.len(), out.edges.len(), res.truncated));
                let _ = ev.send(ToJs::SetGraph {
                    graph: out,
                    fresh: false,
                    sent_ms: sent_ms(),
                });
                region_expanded.set(false);
                region_sources.set(
                    res.nodes
                        .iter()
                        .map(|n| (n.id.to_string(), handle.source.clone()))
                        .collect(),
                );
                if res
                    .nodes
                    .iter()
                    .any(|n| n.props.contains_key("coarse.members"))
                {
                    let (graph, _) = database_graph(&res);
                    let _ = ev.send(serde_json::json!({"kind":"coarseBase","graph":serde_json::to_string(&graph).unwrap_or_default()}));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if std::env::var_os("MOONKALE_GRAPH_PROFILE").is_some() {
                    eprintln!(
                        "graph profile: query_ms={query_ms} payload_ms={payload_ms} query_payload_send_ms={}",
                        (sent_ms() - profile_start)
                    );
                }
                let _ = (query_ms, payload_ms);
                shown.set(
                    res.nodes
                        .into_iter()
                        .map(|n| (n.id.to_string(), n))
                        .collect(),
                );
                #[cfg(not(target_arch = "wasm32"))]
                if std::env::var_os("MOONKALE_GRAPH_PROFILE").is_some() {
                    eprintln!(
                        "graph profile: query_to_shown_ms={}",
                        sent_ms() - profile_start
                    );
                }
            });
            return;
        }
        load_gen.set(gen);
        let indices: Vec<_> = match picked_index {
            Some(one) => vec![one],
            None => indices,
        };
        if indices.is_empty() {
            counts.set((0, 0, false));
            return;
        }
        let center = match (m, active) {
            (Mode::Local, Some(node)) => Some(node),
            _ => None,
        };
        let previous = *local_center.peek();
        if previous.is_none() && center.is_some() {
            let _ = ev.send(ToJs::Stash { name: "whole" });
        } else if previous.is_some() && center.is_none() {
            let _ = ev.send(ToJs::Unstash { name: "whole" });
        }
        let fresh = center.is_some() && center != previous;
        if center != previous {
            local_center.set(center);
        }
        moonkale_ext_api::crash::spawn(async move {
            let mut kinds = Vec::new();
            if f.files {
                kinds.push(NodeKind::File);
            }
            if f.symbols {
                kinds.push(NodeKind::Symbol);
                kinds.push(NodeKind::definition());
                kinds.push(NodeKind::Custom("rust:Impl".into()));
            }
            if f.folders {
                kinds.push(NodeKind::Directory);
            }
            if f.phantoms {
                kinds.push(NodeKind::Page);
                if f.symbols {
                    kinds.push(NodeKind::Custom(
                        moonkale_core::graph::code::UNRESOLVED.into(),
                    ));
                }
            }
            let query = match (m, active) {
                (Mode::Local, Some(node)) => Query::Neighbours {
                    node,
                    depth: 2,
                    direction: Direction::Both,
                },
                _ => Query::All {
                    limit: GRAPH_LIMIT,
                    kinds: Some(kinds.clone()),
                },
            };
            // One query per index, merged: ids are derived per index so
            // they never collide; with several folders each gets a colour.
            let mut res = moonkale_core::QueryResult::default();
            let mut owner: Vec<usize> = Vec::new();
            let mut source_map = HashMap::new();
            let mut total_measurement = Measurement {
                tier: crate::tier::Tier::Exact,
                nodes: 0,
                exact: true,
            };
            let mut groups: Vec<(String, &'static str)> = Vec::new();
            for (i, index) in indices.iter().enumerate() {
                let choice = choices
                    .get(&index.descriptor.id)
                    .copied()
                    .unwrap_or(Choice::Auto);
                let cached = if m == Mode::Whole {
                    tier_cache.peek().get(&index.descriptor.id).copied()
                } else {
                    None
                };
                let result = crate::tier::load(
                    &crate::tier::CodeGraph(index.source.as_ref(), force_memory),
                    query.clone(),
                    choice,
                    cached,
                )
                .await;
                let (r, measurement) = match result {
                    Ok(result) => result,
                    Err(e) => {
                        if *load_gen.peek() == gen {
                            error.set(Some(e.to_string()));
                        }
                        return;
                    }
                };
                if let Ok(status) = index
                    .source
                    .query(Query::Text {
                        dialect: "code-graph-status".into(),
                        text: String::new(),
                    })
                    .await
                {
                    let reason = status
                        .table
                        .and_then(|t| t.rows.first().and_then(|r| r.first()).cloned())
                        .map(|v| v.to_string())
                        .unwrap_or_default();
                    let previous = cache_health
                        .peek()
                        .get(&index.descriptor.id)
                        .cloned()
                        .unwrap_or_default();
                    if reason != previous {
                        cache_health
                            .write()
                            .insert(index.descriptor.id.clone(), reason);
                        ws.sources.code_graph_status_epoch.with_mut(|e| *e += 1);
                    }
                }
                if *load_gen.peek() != gen {
                    return;
                }
                if m == Mode::Whole {
                    tier_cache
                        .write()
                        .insert(index.descriptor.id.clone(), measurement);
                }
                total_measurement.nodes += measurement.nodes;
                total_measurement.exact &= measurement.exact;
                if measurement.tier == crate::tier::Tier::Coarse {
                    total_measurement.tier = crate::tier::Tier::Coarse;
                }
                source_map.extend(r.nodes.iter().map(|n| {
                    (
                        n.id.to_string(),
                        ws.source(&n.source).unwrap_or_else(|| index.source.clone()),
                    )
                }));
                owner.extend(std::iter::repeat_n(i, r.nodes.len()));
                res.nodes.extend(r.nodes);
                res.edges.extend(r.edges);
                res.truncated |= r.truncated;
                if indices.len() > 1 {
                    let name = index
                        .descriptor
                        .id
                        .as_str()
                        .rsplit('/')
                        .next()
                        .unwrap_or(index.descriptor.id.as_str())
                        .to_string();
                    groups.push((name.clone(), label_color(&name)));
                }
            }
            if *load_gen.peek() != gen {
                return;
            }
            let nodes: Vec<(&Node, Option<&'static str>)> = res
                .nodes
                .iter()
                .zip(owner.iter())
                .filter(|(n, _)| {
                    n.props.contains_key("coarse.members")
                        || kinds.contains(&n.kind)
                        || (f.symbols && n.source.as_str().starts_with("sophia:"))
                })
                .map(|(n, o)| (n, groups.get(*o).map(|g| g.1)))
                .collect();
            let idx: HashMap<_, _> = nodes
                .iter()
                .enumerate()
                .map(|(i, (n, _))| (n.id, i))
                .collect();
            let (layers, counted) =
                annotation_layers(nodes.iter().map(|(n, _)| *n), &hidden_layers.peek());
            annotation_counts.set(counted);
            let out = OutGraph {
                layers,
                nodes: nodes
                    .iter()
                    .map(|(n, color)| OutNode {
                        id: n.id.to_string(),
                        label: &n.label,
                        caption: n.props.get("coarse.members").map(ToString::to_string),
                        kind: kind_name(&n.kind),
                        key: &n.native_key,
                        color: annotations::color_of(n).or(*color),
                        layers: annotations::layer_of(n)
                            .map(Layer::id)
                            .into_iter()
                            .collect(),
                    })
                    .collect(),
                edges: res
                    .edges
                    .iter()
                    .filter_map(|e| {
                        let a = *idx.get(&e.from)?;
                        Some(OutEdge {
                            a,
                            b: *idx.get(&e.to)?,
                            kind: edge_name(&e.kind),
                            color: None,
                            layers: edge_layers(nodes.get(a).map(|(n, _)| *n)),
                        })
                    })
                    .collect(),
            };
            if total_measurement.tier != crate::tier::Tier::Coarse
                && total_measurement.nodes >= 1500
            {
                total_measurement.tier = crate::tier::Tier::Approximate;
            }
            tier_info.set(Some(total_measurement));
            let coarse_base = res
                .nodes
                .iter()
                .any(|n| n.props.contains_key("coarse.members"))
                .then(|| serde_json::to_string(&out).unwrap_or_default());
            counts.set((out.nodes.len(), out.edges.len(), res.truncated));
            legend.set(groups);
            let _ = ev.send(ToJs::SetGraph {
                graph: out,
                fresh,
                sent_ms: sent_ms(),
            });
            region_expanded.set(false);
            region_sources.set(source_map);
            if let Some(graph) = coarse_base {
                let _ = ev.send(serde_json::json!({"kind":"coarseBase","graph":graph}));
            }
            shown.set(
                nodes
                    .into_iter()
                    .map(|(n, _)| (n.id.to_string(), n.clone()))
                    .collect(),
            );
        });
    });

    // What the annotation list is about: one selected node, and the
    // annotations the view holds.
    let annotated = use_memo(move || {
        let selection = selected.read();
        (selection.0.len() == 1)
            .then(|| shown.read().get(&selection.0[0]).cloned())
            .flatten()
    });
    let annotations_loaded = use_memo(move || {
        let shown = shown.read();
        shown
            .values()
            .filter(|n| annotations::is_annotation(n))
            .cloned()
            .collect::<Vec<_>>()
    });
    let (n_nodes, n_edges, truncated) = counts();
    let has_index = ws
        .sources
        .open
        .read()
        .iter()
        .any(|s| s.descriptor.family == SourceFamily::Index);
    // Sources worth drawing besides "every folder": databases (schema
    // graphs), and each folder's own index when more than one is open.
    let index_count = ws
        .sources
        .open
        .read()
        .iter()
        .filter(|s| s.descriptor.family == SourceFamily::Index)
        .count();
    let databases: Vec<(SourceId, String)> = ws
        .sources
        .open
        .read()
        .iter()
        .filter(|s| {
            is_pickable(&s.descriptor.family)
                || (index_count > 1 && s.descriptor.family == SourceFamily::Index)
        })
        .map(|s| {
            let name = if s.descriptor.family == SourceFamily::Index {
                t!(
                    ws,
                    L,
                    "graph-folder",
                    name = s
                        .descriptor
                        .id
                        .as_str()
                        .rsplit('/')
                        .next()
                        .unwrap_or("?")
                        .to_string()
                )
            } else {
                s.descriptor.display_name.clone()
            };
            (s.descriptor.id.clone(), name)
        })
        .collect();
    let picked_is_index = picked()
        .and_then(|p| {
            ws.sources
                .open
                .read()
                .iter()
                .find(|s| s.descriptor.id == p)
                .map(|s| s.descriptor.family == SourceFamily::Index)
        })
        .unwrap_or(false);
    let picked_is_trace = picked()
        .and_then(|p| {
            ws.sources
                .open
                .read()
                .iter()
                .find(|s| s.descriptor.id == p)
                .map(|s| is_trace(&s.descriptor.family))
        })
        .unwrap_or(false);
    let mut paste_open = use_signal(|| false);
    let mut three_d = use_signal(|| false);
    let mut paste_text = use_signal(String::new);
    let has_request = ws.docs.graph_request.read().is_some();
    // A query on the picked folder index, and whether it is what is shown.
    let request_here = ws
        .docs
        .graph_request
        .read()
        .as_ref()
        .is_some_and(|r| picked() == Some(r.source.clone()));
    let index_query = request_here && db_mode() == DbMode::Query;
    let picked_str = picked().map(|p| p.to_string()).unwrap_or_default();
    let choice_source = picked().or_else(|| {
        ws.sources
            .open
            .read()
            .iter()
            .find(|source| source.descriptor.family == SourceFamily::Index)
            .map(|source| source.descriptor.id.clone())
    });
    let is_index = picked().is_none() || picked_is_index;
    let has_any = has_index || !databases.is_empty();

    rsx! {
            moonkale_ext_api::Stylesheet { href: PANEL_CSS }
            div { class: "mk-graph",
                div { class: if egraph_mode() { "mk-graph-toolbar mk-graph-toolbar-egraph" } else { "mk-graph-toolbar" },
                    span {
                        class: "mk-graph-live",
                        role: "status",
                        "aria-live": "polite",
                        {
                            let (sel_nodes, sel_edges) = selected.read().clone();
                            if sel_nodes.is_empty() && sel_edges.is_empty() {
                                t!(ws, L, "graph-selection-none")
                            } else {
                                t!(ws, L, "graph-selection", nodes = sel_nodes.len(), edges = sel_edges.len())
                            }
                        }
                        if let Some(id) = focused.read().clone() { " · {id}" }
                    }
    span { class: "mk-graph-info", "data-nodes": "{n_nodes}", "data-mode": if three_d() { "3d" } else { "2d" }, "data-backend": backend().unwrap_or_default(), "data-module": if loaded() { "loaded" } else { "" },
                        {t!(ws, L, "graph-counts", nodes = n_nodes, edges = n_edges)}
                        if truncated { {t!(ws, L, "graph-truncated")} }
                        if let Some(b) = backend() { " · {b}" }
                    }
                    moonkale_ext_api::icons::ToolbarActions {
                        primary: rsx! { button { class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| { if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(ToJs::Fit); } }), {t!(ws, L, "graph-fit")} } },
                    if egraph_mode() {
                        select { class: "mk-graph-source mk-eclass", value: "{eclass}", aria_label: t!(ws, L, "graph-eclass"),
                            onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| eclass.set(e.value())),
                            for (id, label) in eclasses() { option { key: "{id}", value: "{id}", "{label}" } }
                        }
                        for (label, all, collapsed) in [(t!(ws, L, "graph-collapse-class"), false, true), (t!(ws, L, "graph-expand-class"), false, false), (t!(ws, L, "graph-collapse-all"), true, true), (t!(ws, L, "graph-expand-all"), true, false)] {
                            button { key: "{label}", class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| {
                                if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(serde_json::json!({"kind":"collapseEclass", "id":if all { String::new() } else { eclass() }, "collapsed":collapsed})); }
                            }), {label} }
                        }
                        label { class: "mk-graph-check", input { r#type: "checkbox", checked: provenance(), onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                            provenance.set(e.checked());
                            if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(serde_json::json!({"kind":"provenance", "visible":e.checked()})); }
                        } )} {t!(ws, L, "graph-provenance")} }
                        button { class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| { error.set(None); egraph_mode.set(false); }), {t!(ws, L, "graph-exit-egraph")} }
                    }
                    if !egraph_mode() {
                        for (layer, n) in annotation_counts() {
                            label { key: "{layer.id()}", class: "mk-graph-check", "data-layer": "{layer.id()}",
                                input { r#type: "checkbox", checked: !hidden_layers.read().contains(&layer), onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                                    let visible = e.checked();
                                    hidden_layers.with_mut(|h| if visible { h.remove(&layer); } else { h.insert(layer); });
                                    if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(serde_json::json!({"kind":"layerVisibility", "id":layer.id(), "visible":visible})); }
                                }) }
                                "{layer_name(ws, layer)} ({n})"
                            }
                        }
                        // Annotations are listed last, so a cap cuts them first.
                        if truncated && picked().is_some_and(|s| s.as_str().starts_with("sophia:")) {
                            span { class: "mk-graph-annotations-cut", {t!(ws, L, "graph-annotations-cut")} }
                        }
                    }
                    if !egraph_mode() && !databases.is_empty() {
                        select { class: "mk-graph-source", title: t!(ws, L, "graph-source-title"),
                            value: "{picked_str}",
                            onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                                let v = e.value();
                                picked.set(if v.is_empty() { None } else { Some(SourceId::new(v)) });
                                if db_mode() == DbMode::Query { db_mode.set(DbMode::Data); }
                            }),
                            option { value: "", selected: picked().is_none(), if index_count > 1 { {t!(ws, L, "graph-all-folders")} } else { {t!(ws, L, "graph-index")} } }
                            for (sid, name) in databases.iter() {
                                option { key: "{sid}", value: "{sid}", selected: picked().as_ref() == Some(sid), "{name}" }
                            }
                        }
                    }
                    if !egraph_mode() {
                    if picked_is_trace {
                        span { class: "mk-graph-modes", span { class: "mk-muted", {t!(ws, L, "graph-trace-modes")} } }
                    } else if is_index {
                        span { class: "mk-graph-modes",
                            button { class: if mode() == Mode::Whole && !index_query { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| { if db_mode() == DbMode::Query { db_mode.set(DbMode::Data); } mode.set(Mode::Whole); }), {t!(ws, L, "graph-whole")} }
                            button { class: if mode() == Mode::Local && !index_query { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| { if db_mode() == DbMode::Query { db_mode.set(DbMode::Data); } mode.set(Mode::Local); }), title: t!(ws, L, "graph-local-title"), {t!(ws, L, "graph-local")} }
                            if request_here {
                                button { class: if index_query { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| db_mode.set(DbMode::Query)), title: t!(ws, L, "graph-query-title"), {t!(ws, L, "graph-query")} }
                            }
                        }
                    } else {
                        span { class: "mk-graph-modes",
                            button { class: if db_mode() == DbMode::Data { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| db_mode.set(DbMode::Data)), title: t!(ws, L, "graph-data-title"), {t!(ws, L, "graph-data")} }
                            button { class: if db_mode() == DbMode::Schema { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| db_mode.set(DbMode::Schema)), title: t!(ws, L, "graph-schema-title"), {t!(ws, L, "graph-schema")} }
                            if has_request {
                                button { class: if db_mode() == DbMode::Query { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| db_mode.set(DbMode::Query)), title: t!(ws, L, "graph-query-title"), {t!(ws, L, "graph-query")} }
                            }
                        }
                        if db_mode() != DbMode::Schema {
                            span { class: "mk-graph-legend",
                                for (name, color) in legend() {
                                    span { key: "{name}", class: "mk-graph-legend-item", span { class: "mk-graph-swatch", style: "background: {color}" } "{name}" }
                                }
                            }
                        }
                    }
                    }
                    if !egraph_mode() && is_index && !legend().is_empty() {
                        span { class: "mk-graph-legend",
                            for (name, color) in legend() {
                                span { key: "{name}", class: "mk-graph-legend-item", span { class: "mk-graph-swatch", style: "background: {color}" } "{name}" }
                            }
                        }
                    }
                    if !egraph_mode() && is_index {
                        label { class: "mk-graph-check", input { r#type: "checkbox", checked: filters().files, onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| filters.with_mut(|f| f.files = e.checked()) )} {t!(ws, L, "graph-files")} }
                        label { class: "mk-graph-check", input { r#type: "checkbox", checked: filters().symbols, onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| filters.with_mut(|f| f.symbols = e.checked()) )} {t!(ws, L, "graph-symbols")} }
                        label { class: "mk-graph-check", input { r#type: "checkbox", checked: filters().folders, onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| filters.with_mut(|f| f.folders = e.checked()) )} {t!(ws, L, "graph-folders")} }
                        label { class: "mk-graph-check", input { r#type: "checkbox", checked: filters().phantoms, onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| filters.with_mut(|f| f.phantoms = e.checked()) )} {t!(ws, L, "graph-unresolved")} }
                    }
                    if !egraph_mode() {
                        if let Some(info) = tier_info() {
                            span { class: "mk-graph-tier", "data-tier": info.tier.name(), "data-source-nodes": "{info.nodes}",
                                {t!(ws, L, "graph-tier-indicator", tier = match info.tier { crate::tier::Tier::Exact => t!(ws, L, "graph-tier-exact"), crate::tier::Tier::Approximate => t!(ws, L, "graph-tier-approximate"), crate::tier::Tier::Coarse => t!(ws, L, "graph-tier-coarse") }, nodes = info.nodes)}
                                if !info.exact { " +" }
                            }
                        }
                        if region_expanded() {
                            button { class: "mk-btn mk-graph-coarse-collapse", onclick: moonkale_ext_api::crash::event(move |_| {
                                if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(serde_json::json!({"kind":"coarseCollapse"})); }
                                region_expanded.set(false);
                            }), {t!(ws, L, "graph-coarse-collapse")} }
                        }
                        select { class: "mk-graph-tier-choice", aria_label: t!(ws, L, "graph-tier-choice"),
                            value: choice_source.clone().and_then(|id| tier_choices.read().get(&id).copied()).unwrap_or(Choice::Auto).name(),
                            onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                                pending_db.set(None);
                                if let Some(id) = picked() {
                                    tier_cache.write().remove(&id);
                                    tier_choices.write().insert(id, Choice::parse(&e.value()));
                                } else {
                                    let ids: Vec<_> = ws.sources.open.peek().iter().filter(|s| s.descriptor.family == SourceFamily::Index).map(|s| s.descriptor.id.clone()).collect();
                                    tier_cache.write().clear();
                                    tier_choices.with_mut(|choices| { for id in ids { choices.insert(id, Choice::parse(&e.value())); } });
                                }
                            }),
                            option { value: "auto", {t!(ws, L, "graph-tier-auto")} }
                            option { value: "detailed", {t!(ws, L, "graph-tier-detailed")} }
                            option { value: "coarse", {t!(ws, L, "graph-tier-coarse")} }
                        }
                        button { class: "mk-btn mk-graph-reload", onclick: moonkale_ext_api::crash::event(move |_| {
                            pending_db.set(None);
                            tier_cache.write().clear();
                            tier_reload.with_mut(|n| *n += 1);
                        }), {t!(ws, L, "graph-tier-reload")} }
                    }
                    span { class: "mk-graph-spacer" }


                    button { class: if paste_open() { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| paste_open.toggle()), title: t!(ws, L, "graph-trace-title"), {t!(ws, L, "graph-trace")} }

                    button { class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| { if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(ToJs::Relayout); } }), {t!(ws, L, "graph-relayout")} }
                    button { class: if three_d() { "mk-btn mk-btn-on" } else { "mk-btn" }, title: t!(ws, L, "graph-3d-title"),
                        onclick: moonkale_ext_api::crash::event(move |_| {
                            let next = !three_d();
                            three_d.set(next);
                            if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(ToJs::SetMode { mode: if next { "3d" } else { "2d" } }); }
                        }),
                        "3D"
                    }

                    }
                }
                if paste_open() {
                    div { class: "mk-graph-paste",
                        textarea { class: "mk-graph-paste-text", rows: 6, placeholder: t!(ws, L, "graph-paste-placeholder"),
                            value: "{paste_text}", oninput: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| paste_text.set(e.value()) )}
                        div { class: "mk-graph-paste-actions",
                            button { class: "mk-btn mk-egraph-load", onclick: moonkale_ext_api::crash::event(move |_| {
                                if let Some(ev) = eval.peek().as_ref() {
                                    let gen = *load_gen.peek() + 1;
                                    load_gen.set(gen);
                                    egraph_mode.set(true);
                                    shown.write().clear();
                                    selected.set((Vec::new(), Vec::new()));
                                    provenance.set(true);
                                    let _ = ev.send(serde_json::json!({"kind":"setEgraph", "graph":paste_text.peek().as_str(), "error":t!(ws, L, "graph-egraph-invalid")}));
                                    paste_open.set(false);
                                }
                            }), {t!(ws, L, "graph-egraph-load")} }

                            button { class: "mk-btn mk-btn-on", onclick: moonkale_ext_api::crash::event(move |_| {
                                let mut ws = ws;
                                let traces = moonkale_trace::parse(&paste_text.peek());
                                if traces.is_empty() {
                                    ws.set_status(t!(ws, L, "graph-no-trace"));
                                } else {
                                    for t in &traces {
                                        let unique = ws.next_unique();
                                        ws.add_source(std::sync::Arc::new(moonkale_trace::TraceSource::new(t, unique)));
                                    }
                                    paste_open.set(false);
                                }
                            }), {t!(ws, L, "graph-draw")} }
                            button { class: "mk-btn", onclick: moonkale_ext_api::crash::event(move |_| paste_open.set(false)), {t!(ws, L, "cancel")} }
                        }
                    }
                }
                {
                    #[cfg(feature = "structural-edits")]
                    { rsx! { crate::structural::StructuralControls { ws, selected: {
                        let selection = selected.read();
                        if selection.0.len() == 1 { shown.read().get(&selection.0[0]).cloned() } else { None }
                    } } } }
                    #[cfg(not(feature = "structural-edits"))]
                    { rsx! {} }
                }
                div { class: "mk-graph-host", onmounted: moonkale_ext_api::crash::event(mount),
                    canvas { id: "{id}-gl", class: "mk-graph-canvas" }
                    canvas { id: "{id}-ov", class: "mk-graph-canvas mk-graph-overlay" }
                    crate::annotations::AnnotationList { ws, selected: annotated, loaded: annotations_loaded }
                    crate::sharing::SharedPointers { ws, id: id.clone(), view_key: format!("graph:{}:{}:{}:{}:{}:{}", picked().as_ref().map_or("index", |p|p.as_str()), local_center().map_or_else(||"whole".into(), |n|n.to_string()), filters().files, filters().symbols, filters().folders, filters().phantoms) }
                    if !has_any && !egraph_mode() {
                        div { class: "mk-graph-empty", {t!(ws, L, "graph-empty")} }
                    }
                    if let (true, Some(err)) = (has_any || egraph_mode(), error()) {
                        div { class: "mk-graph-empty mk-graph-error", {t!(ws, L, "graph-failed", error = err.to_string())} }
                    }
                    if let Some(FromJs::Hover { id: Some(_), label, node_kind, key, x, y }) = hover() {
                        {
                            let label = label.unwrap_or_default();
                            let meta = format!("{} · {}", node_kind.unwrap_or_default(), key.unwrap_or_default());
                            let (px, py) = (x.unwrap_or(0.0) + 14.0, y.unwrap_or(0.0) + 14.0);
                            rsx! {
                                div { class: "mk-graph-popup", style: "left: {px}px; top: {py}px;",
                                    div { class: "mk-graph-popup-title", "{label}" }
                                    div { class: "mk-graph-popup-meta", "{meta}" }
                                    div { class: "mk-graph-popup-hint", "double-click to open" }
                                }
                            }
                        }
                    }
                }
            }
        }
}

/// Double-click: files open directly; a symbol opens the file that defines it.
async fn open_node(mut ws: Workspace, node: Node) {
    // Trace nodes point into the folder: `path` or `path:line[:col]`.
    let from_trace = ws
        .sources
        .open
        .peek()
        .iter()
        .any(|s| s.descriptor.id == node.source && is_trace(&s.descriptor.family));
    if from_trace {
        if let Some(hash) = node.native_key.strip_prefix("commit:") {
            ws.set_status(t!(
                ws,
                L,
                "graph-commit",
                hash = hash.to_string(),
                label = node.label.clone()
            ));
            return;
        }
        let (path, line, col) = split_location(&node.native_key);
        match ws.open_relative_path(&path).await {
            Ok(n) => {
                let _ = ws
                    .reveal(n, line.saturating_sub(1), col.saturating_sub(1))
                    .await;
            }
            Err(_) => ws.set_status(t!(ws, L, "graph-not-in-folder", path = path.to_string())),
        }
        return;
    }
    let store_text = node.content.is_some()
        && ws.sources.open.peek().iter().any(|s| {
            s.descriptor.id == node.source
                && (s.descriptor.truth == moonkale_core::SourceTruth::Store
                    || s.descriptor.id.as_str().starts_with("sophia:"))
        });
    if store_text {
        if let Err(e) = ws.open_node(node).await {
            ws.set_status(e.to_string());
        }
        return;
    }
    match node.kind {
        NodeKind::File => {
            if let Err(e) = ws.open_node(node).await {
                ws.set_status(e.to_string());
            }
        }
        k if k.is_definition() || matches!(&k, NodeKind::Custom(name) if name == "rust:Impl") => {
            let Some(index) = ws.index() else { return };
            if let Ok(res) = index
                .source
                .query(Query::Neighbours {
                    node: node.id,
                    depth: 1,
                    direction: Direction::In,
                })
                .await
            {
                if let Some(file) = res.nodes.into_iter().find(|n| n.kind == NodeKind::File) {
                    if let Err(e) = ws.open_node(file).await {
                        ws.set_status(e.to_string());
                    }
                }
            }
        }
        NodeKind::Table => {
            if let Err(e) = ws.open_node(node).await {
                ws.set_status(e.to_string());
            }
        }
        _ => ws.set_status(t!(
            ws,
            L,
            "graph-nothing-to-open",
            label = node.label.clone()
        )),
    }
}

/// `path[:line[:col]]` → `(path, line, col)` (0 when absent).
fn split_location(key: &str) -> (String, u32, u32) {
    let mut parts = key.rsplitn(3, ':');
    let a = parts.next().unwrap_or("");
    let b = parts.next();
    let c = parts.next();
    match (a.parse::<u32>(), b.and_then(|x| x.parse::<u32>().ok()), c) {
        (Ok(col), Some(line), Some(path)) => (path.to_string(), line, col),
        (Ok(line), _, _) if b.is_some() => (key[..key.len() - a.len() - 1].to_string(), line, 0),
        _ => (key.to_string(), 0, 0),
    }
}

/// A middle-click shares the symbol-to-file resolution, without activation.
async fn open_beside(ws: Workspace, node: Node) {
    let mut target = node;
    if target.content.is_some()
        && ws.sources.open.peek().iter().any(|source| {
            source.descriptor.id == target.source
                && source.descriptor.truth == moonkale_core::SourceTruth::Store
        })
    {
        let _ = ws.load_node_guarded(target, || true).await;
        return;
    }
    if target.kind.is_definition()
        || matches!(&target.kind, NodeKind::Custom(kind) if kind == "rust:Impl")
    {
        let Some(index_node) = ws.index_node(&target).await else {
            return;
        };
        let Some(index) = ws.index() else {
            return;
        };
        let Ok(result) = index
            .source
            .query(Query::Neighbours {
                node: index_node.id,
                depth: 1,
                direction: Direction::In,
            })
            .await
        else {
            return;
        };
        let Some(file) = result
            .nodes
            .into_iter()
            .find(|node| node.kind == NodeKind::File)
        else {
            return;
        };
        target = file;
    }
    let _ = ws.load_node_guarded(target, || true).await;
}

#[cfg(test)]
#[path = "../../../sources/unison/tests/support/mod.rs"]
mod unison_fixture;

#[cfg(test)]
mod store_tests {
    use super::*;
    use moonkale_core::{Source, SourceTruth};
    #[test]
    fn pending_reads_only_coalesce_with_the_current_source_query_and_epoch() {
        let source: std::sync::Arc<dyn moonkale_core::Source> =
            std::sync::Arc::new(moonkale_sources_sophia::SophiaSource::sample().unwrap());
        let query = Query::All {
            limit: GRAPH_LIMIT,
            kinds: None,
        };
        let pending = PendingDatabaseLoad {
            source: source.clone(),
            epoch: 4,
            generation: 7,
            query: query.clone(),
        };
        assert!(pending.matches(&source, 4, 7, &query));
        assert!(!pending.matches(&source, 5, 7, &query));
        assert!(
            !pending.matches(&source, 4, 8, &query),
            "navigating away invalidates a pending read"
        );
        assert!(!pending.matches(
            &source,
            4,
            7,
            &Query::All {
                limit: GRAPH_LIMIT,
                kinds: Some(vec![NodeKind::Vertex])
            }
        ));
        assert!(!pending.matches(
            &source,
            4,
            7,
            &Query::Text {
                dialect: "query".into(),
                text: "different".into()
            }
        ));
        let reopened: std::sync::Arc<dyn moonkale_core::Source> =
            std::sync::Arc::new(moonkale_sources_sophia::SophiaSource::sample().unwrap());
        assert!(!pending.matches(&reopened, 4, 7, &query));
    }

    #[test]
    fn eval_graph_string_round_trips_unicode_and_script_like_content() {
        let label = "λ 中文 \"quote\" \n </script><script>throw 1</script>";
        let graph = OutGraph {
            layers: Vec::new(),
            nodes: vec![OutNode {
                id: "id".into(),
                label,
                caption: None,
                kind: "symbol",
                key: "a\\b",
                color: None,
                layers: Vec::new(),
            }],
            edges: vec![],
        };
        let wire = serde_json::to_value(ToJs::SetGraph {
            graph,
            fresh: true,
            sent_ms: 0.0,
        })
        .unwrap();
        let script = wire.to_string();
        let message: serde_json::Value = serde_json::from_str(&script).unwrap();
        let graph: serde_json::Value =
            serde_json::from_str(message["graph"].as_str().unwrap()).unwrap();
        assert_eq!(graph["nodes"][0]["label"], label);
        assert_eq!(graph["nodes"][0]["key"], "a\\b");
        assert_eq!(message["fresh"], true);
    }

    /// Manual P-224 benchmark; only a disposable copy of a store is opened.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn profile_store_payload() {
        let path = std::env::var("MOONKALE_GRAPH_STORE").expect("store copy");
        let start = std::time::Instant::now();
        let source = moonkale_sources_sophia::SophiaSource::open(path)
            .await
            .unwrap();
        eprintln!("open_ms={}", start.elapsed().as_millis());
        for run in 0..2 {
            let start = std::time::Instant::now();
            let r = source
                .query(Query::All {
                    limit: GRAPH_LIMIT,
                    kinds: None,
                })
                .await
                .unwrap();
            let query_ms = start.elapsed().as_millis();
            let start = std::time::Instant::now();
            let (out, _) = database_graph(&r);
            let payload_ms = start.elapsed().as_millis();
            let start = std::time::Instant::now();
            let json = serde_json::to_vec(&out).unwrap();
            let serialize_ms = start.elapsed().as_millis();
            let bridge_graph = database_graph(&r).0;
            let start = std::time::Instant::now();
            let value = serde_json::to_value(ToJs::SetGraph {
                graph: bridge_graph,
                fresh: false,
                sent_ms: sent_ms(),
            })
            .unwrap();
            let value_ms = start.elapsed().as_millis();
            let start = std::time::Instant::now();
            let script = value.to_string();
            eprintln!(
                "eval_to_value_ms={value_ms} eval_to_string_ms={} eval_bytes={}",
                start.elapsed().as_millis(),
                script.len()
            );
            eprintln!("run={run} nodes={} edges={} query_ms={query_ms} payload_ms={payload_ms} serialize_ms={serialize_ms} bytes={}", out.nodes.len(), out.edges.len(), json.len());
            if run == 1 {
                std::fs::write(
                    std::env::var("MOONKALE_GRAPH_PAYLOAD").expect("output"),
                    json,
                )
                .unwrap();
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn unison_namespaces_and_definitions_reach_renderer() {
        let Some(bin) = super::unison_fixture::ucm() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_DATA_HOME", tmp.path().join("data"));
        let root = tmp.path().join("draw.unison");
        super::unison_fixture::transcript(&bin, tmp.path(), &root, super::unison_fixture::INITIAL);
        let source = moonkale_sources_unison::UnisonSource::open(root)
            .await
            .unwrap();
        assert_eq!(source.descriptor().truth, SourceTruth::Store);
        let r = source
            .query(Query::All {
                limit: GRAPH_LIMIT,
                kinds: data_kinds(&source.descriptor()),
            })
            .await
            .unwrap();
        let (out, _) = database_graph(&r);
        let json = serde_json::to_value(&out).unwrap();
        assert!(json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "directory"));
        assert!(json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "symbol"));
        assert!(out.nodes.iter().any(|n| n.label == "ns.a"));
        assert!(out.edges.iter().any(|e| e.kind == "contains"));
        assert!(out.edges.iter().any(|e| e.kind == "references"));
        assert!(out
            .edges
            .iter()
            .all(|e| e.a < out.nodes.len() && e.b < out.nodes.len()));
    }

    // WP-68, Sophia SPEC-004 §9.1: the sample store draws.
    #[tokio::test(flavor = "multi_thread")]
    async fn sophia_names_and_definitions_reach_renderer() {
        let source = moonkale_sources_sophia::SophiaSource::sample().unwrap();
        let r = source
            .query(Query::All {
                limit: GRAPH_LIMIT,
                kinds: data_kinds(&source.descriptor()),
            })
            .await
            .unwrap();
        let (out, _) = database_graph(&r);
        let json = serde_json::to_value(&out).unwrap();
        let nodes = json["nodes"].as_array().unwrap();
        assert!(nodes.iter().any(|n| n["kind"] == "symbol"), "{nodes:?}");
        assert!(out.nodes.iter().any(|n| n.label == "add"));
        assert!(nodes.iter().any(|n| n["kind"] == "directory"));
        assert!(out.nodes.iter().any(|n| n.label == "sample"));
        assert!(out.edges.iter().any(|e| e.kind == "contains"));
        assert!(out.edges.iter().any(|e| e.kind == "references"));
        assert!(out
            .edges
            .iter()
            .all(|e| e.a < out.nodes.len() && e.b < out.nodes.len()));
    }
}
