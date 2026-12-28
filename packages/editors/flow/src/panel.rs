//! The flow editor panel: the graph engine's edit mode over one
//! `*.flow.json` document — a palette of the enabled libraries' blocks,
//! typed wiring (the engine emits `connect`; this panel validates with
//! `unify` and adds the wire — the renderer never mutates the model,
//! ADR-0018), per-block parameters in the side editor of the selected
//! block (one HTML editor, spec 031 §7 — no per-node DOM), validation and
//! codegen.
//!
//! State: the `Flow` signal is the working copy; every change is
//! serialised back into the `Document` (dirty → Save, like any editor)
//! and re-sent to the canvas, which matches by id and keeps the live
//! positions. The document is re-read only when its text is replaced from
//! outside (reload). A block's position is the document's — the canvas
//! reports `moved` and the panel harvests the coordinates back.

use crate::L;
use dioxus::document::{self, Eval};
use dioxus::prelude::*;
use moonkale_canvas_layer::{CanvasCamera, CanvasHeader, CanvasItem, CanvasLayer, CardDrag};
use moonkale_core::NodeId as CoreNodeId;
use moonkale_ext_api::flow::{
    bipartite_refusal, channel_refusal, directed_end, find_kind, inner_ports, plates_of, validate,
    wire_refusal, Block, BlockPorts, Direction, Flow, FlowLibrary, ParamKind, Plate, Port,
    PortType, Role, Space, Subflow, Wire, BOUNDARY,
};
use moonkale_ext_api::{t, Workspace};
use moonkale_graph_assets::{RENDER_JS, RENDER_WASM};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const CSS: Asset = asset!("/assets/flow.css");

/// The engine's block half-width (world units; `RECT_WIDTH` there).
const BLOCK_W: f32 = 46.0;

/// A hue per block kind, so two libraries' blocks read apart at a glance
/// (the label-colour trick from the graph panel).
const PALETTE: [&str; 12] = [
    "#f2a03d", "#4fb3e8", "#8ccf6a", "#e86b8a", "#b48cf0", "#f0d55a", "#4fd6c2", "#f07c4f",
    "#9ab7ff", "#d69bd6", "#a8d86b", "#ff9fb3",
];

fn kind_color(kind: &str) -> &'static str {
    let h = kind
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33).wrapping_add(b as u32));
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

/// A port's colour by what it carries — the types read at a glance while
/// wiring (spec 031 §2: typed-looking boundary markers).
fn port_color(ty: &PortType) -> &'static str {
    match ty {
        PortType::Any => "#8b93a5",
        // A value in a space is a number too (ADR-0032).
        PortType::Scalar | PortType::Value { .. } => "#8ccf6a",
        PortType::Tensor { .. } => "#ffe459",
        PortType::Named { .. } => "#e86b8a",
    }
}

// ---- the engine's wire format (one conversion site, ADR-0018 §2) --------

#[derive(Serialize)]
struct OutNode<'a> {
    id: String,
    label: &'a str,
    /// The block's `library/kind` (the engine's own `kind` field); the
    /// explicit `color` decides how it draws.
    kind: &'a str,
    color: &'static str,
    shape: &'static str,
    width: f32,
    height: f32,
    pos: [f32; 2],
    pinned: bool,
    /// The kind's schematic (ADR-0024): SVG path data in the block's box.
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<&'a str>,
    /// Quarter turns clockwise and the mirror (ADR-0024 §5).
    turn: u8,
    mirror: bool,
    /// The filled caption line (ADR-0024 §6).
    #[serde(skip_serializing_if = "Option::is_none")]
    caption: Option<String>,
}

#[derive(Serialize)]
struct OutEdge<'a> {
    id: &'a str,
    a: usize,
    b: usize,
    directed: bool,
    a_port: &'a str,
    b_port: &'a str,
    route: OutRoute,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<&'static str>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum OutRoute {
    Ortho {},
}

#[derive(Serialize)]
struct OutPort {
    node: usize,
    name: String,
    side: &'static str,
    offset: f32,
    direction: &'static str,
    color: &'static str,
}

/// A plate as the engine's group (ADR-0032 §5, spec 031 §4): a tinted
/// hull around its members, its label the multiplicity badge.
#[derive(Serialize, Debug, PartialEq)]
struct OutGroup {
    id: String,
    label: String,
    members: Vec<String>,
    badge: bool,
}

#[derive(Serialize)]
struct OutScene<'a> {
    nodes: Vec<OutNode<'a>>,
    edges: Vec<OutEdge<'a>>,
    ports: Vec<OutPort>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    groups: Vec<OutGroup>,
}

/// Where each wire of the open scope begins and ends, as the engine draws it:
/// at its ports, which stand just outside their blocks (`inside` names the
/// subsystem blocks entered).
pub(crate) fn wire_ends(
    flow: &Flow,
    libs: &[FlowLibrary],
    inside: &[String],
) -> BTreeMap<String, [[f32; 2]; 2]> {
    /// The engine's `frame::PORT_STANDOFF`.
    const STANDOFF: f32 = 2.5;
    let mut open = None;
    let mut blocks = &flow.blocks[..];
    for id in inside {
        let sub = blocks.iter().find(|b| b.id == *id);
        let Some(sub) = sub.and_then(|b| flow.subflow(b.subflow.as_deref()?)) else {
            return BTreeMap::new();
        };
        blocks = &sub.blocks;
        open = Some(sub);
    }
    let scene = match open {
        Some(sub) => subflow_scene(flow, sub, libs, &[]),
        None => to_scene(flow, libs, &[]),
    };
    let ports: BTreeMap<(usize, &str), &OutPort> = scene
        .ports
        .iter()
        .map(|p| ((p.node, p.name.as_str()), p))
        .collect();
    let anchor = |node: usize, port: &str| {
        let Some(n) = scene.nodes.get(node) else {
            return [0.0, 0.0];
        };
        let Some(p) = ports.get(&(node, port)) else {
            return n.pos;
        };
        let sideways = matches!(p.side, "left" | "right");
        let (out, along) = match (n.shape, sideways) {
            ("circle", _) => (n.width, n.width),
            (_, true) => (n.width, n.height),
            (_, false) => (n.height, n.width),
        };
        let away = if matches!(p.side, "left" | "top") {
            -1.0
        } else {
            1.0
        } * (out + STANDOFF);
        let across = (p.offset - 0.5) * along * 2.0;
        if sideways {
            [n.pos[0] + away, n.pos[1] + across]
        } else {
            [n.pos[0] + across, n.pos[1] + away]
        }
    };
    let ends = scene.edges.iter().map(|e| {
        (
            e.id.to_string(),
            [anchor(e.a, e.a_port), anchor(e.b, e.b_port)],
        )
    });
    ends.collect()
}

/// A scope's plates as groups, outermost first so inner hulls draw on
/// top: a block is a member of its plate and of every plate around it.
fn plate_groups(plates: &[Plate], blocks: &[Block]) -> Vec<OutGroup> {
    let mut out: Vec<(usize, OutGroup)> = plates
        .iter()
        .map(|p| {
            let depth = plates_of(
                plates,
                &Block {
                    plate: Some(p.id.clone()),
                    ..Default::default()
                },
            )
            .len();
            let members = blocks
                .iter()
                .filter(|b| plates_of(plates, b).iter().any(|q| q.id == p.id))
                .map(|b| b.id.clone())
                .collect();
            (
                depth,
                OutGroup {
                    id: format!("plate:{}", p.id),
                    label: p.label(),
                    members,
                    badge: true,
                },
            )
        })
        .collect();
    out.sort_by_key(|(d, _)| *d);
    out.into_iter().map(|(_, g)| g).collect()
}

/// `Flow` → the engine's scene. The ids are the blocks' and wires' ids, so
/// the engine's incremental `set_graph` keeps the live positions and the
/// selection across every sync. The root scope; an entered subflow draws
/// through [`subflow_scene`] — the engine never learns which level it
/// holds (ADR-0021 §4).
fn to_scene<'a>(flow: &'a Flow, libs: &'a [FlowLibrary], issues: &[Issue]) -> OutScene<'a> {
    let mut b = SceneBuilder::default();
    for block in flow.blocks.iter() {
        let resolved = flow.ports_of(libs, block);
        let bad = issues.iter().any(|x| x.about == block.id);
        b.push(BlockOut {
            id: block.id.clone(),
            name: display_name(block, resolved.as_ref()),
            kind: if block.subflow.is_some() {
                "subflow"
            } else {
                block.kind.as_str()
            },
            color: if bad {
                "#e86b6a"
            } else if block.subflow.is_some() {
                "#b48cf0"
            } else {
                kind_color(&block.kind)
            },
            pos: [block.x as f32, block.y as f32],
            turn: block.turn,
            mirror: block.mirror,
            caption: caption_for(
                block,
                resolved.as_ref(),
                &flow.blocks,
                &flow.wires,
                flow,
                libs,
            ),
            resolved,
        });
    }
    let mut scene = b.edges(
        &flow.wires,
        &|id, port| {
            flow.blocks
                .iter()
                .find(|x| x.id == id)
                .and_then(|x| flow.ports_of(libs, x))
                .is_some_and(|p| p.connections.iter().any(|p| p.name == port))
        },
        &|w| directed_end(flow, libs, None, w),
        issues,
        "",
    );
    scene.groups = plate_groups(&flow.plates, &flow.blocks);
    scene
}

/// An entered subflow's scene (ADR-0021 §3-4): its own blocks and wires,
/// plus one pseudo-block per declared boundary port — a declared input
/// on the left edge (a source inside), an output on the right (a
/// sink), a pin on the top — placed by the panel, never stored. The
/// declaration is the truth; the pseudo-block is the illusion.
fn subflow_scene<'a>(
    flow: &'a Flow,
    sub: &'a Subflow,
    libs: &'a [FlowLibrary],
    issues: &[Issue],
) -> OutScene<'a> {
    let mut b = SceneBuilder::default();
    let boundary_of = |p: &Port| format!("{BOUNDARY}{}", p.name);
    for (j, p) in sub.inputs.iter().enumerate() {
        b.push(BlockOut {
            id: boundary_of(p),
            name: p.name.as_str(),
            kind: "boundary/in",
            color: "#9ab7ff",
            pos: [30.0, 60.0 + 80.0 * j as f32],
            turn: 0,
            mirror: false,
            caption: None,
            resolved: Some(BlockPorts {
                name: &p.name,
                inputs: &[],
                outputs: std::slice::from_ref(p),
                connections: &[],
                params: &[],
                role: None,
                symbol: None,
                caption: None,
            }),
        });
    }
    for (j, p) in sub.outputs.iter().enumerate() {
        b.push(BlockOut {
            id: boundary_of(p),
            name: p.name.as_str(),
            kind: "boundary/out",
            color: "#9ab7ff",
            pos: [630.0, 60.0 + 80.0 * j as f32],
            turn: 0,
            mirror: false,
            caption: None,
            resolved: Some(BlockPorts {
                name: &p.name,
                inputs: std::slice::from_ref(p),
                outputs: &[],
                connections: &[],
                params: &[],
                role: None,
                symbol: None,
                caption: None,
            }),
        });
    }
    for (j, p) in sub.connections.iter().enumerate() {
        b.push(BlockOut {
            id: boundary_of(p),
            name: p.name.as_str(),
            kind: "boundary/pin",
            color: "#9ab7ff",
            pos: [330.0, 40.0 + 70.0 * j as f32],
            turn: 0,
            mirror: false,
            caption: None,
            // A factor subsystem's pin is the outer variable seen from
            // inside (ADR-0022 stage C): it draws as a variable's circle
            // and inner factors attach to it.
            resolved: Some(BlockPorts {
                name: &p.name,
                inputs: &[],
                outputs: &[],
                connections: std::slice::from_ref(p),
                params: &[],
                role: sub.boundary_role(),
                symbol: None,
                caption: None,
            }),
        });
    }
    for block in sub.blocks.iter() {
        let resolved = flow.ports_of(libs, block);
        let bad = issues
            .iter()
            .any(|x| x.about == format!("{}/{}", sub.id, block.id));
        b.push(BlockOut {
            id: block.id.clone(),
            name: display_name(block, resolved.as_ref()),
            kind: if block.subflow.is_some() {
                "subflow"
            } else {
                block.kind.as_str()
            },
            color: if bad {
                "#e86b6a"
            } else if block.subflow.is_some() {
                "#b48cf0"
            } else {
                kind_color(&block.kind)
            },
            pos: [block.x as f32, block.y as f32],
            turn: block.turn,
            mirror: block.mirror,
            caption: caption_for(
                block,
                resolved.as_ref(),
                &sub.blocks,
                &sub.wires,
                flow,
                libs,
            ),
            resolved,
        });
    }
    let mut scene = b.edges(
        &sub.wires,
        &|id, port| {
            if let Some(name) = id.strip_prefix(BOUNDARY) {
                sub.connections
                    .iter()
                    .any(|p| p.name == name && p.name == port)
            } else {
                sub.blocks
                    .iter()
                    .find(|x| x.id == id)
                    .and_then(|x| flow.ports_of(libs, x))
                    .is_some_and(|p| p.connections.iter().any(|p| p.name == port))
            }
        },
        &|w| directed_end(flow, libs, Some(sub), w),
        issues,
        &sub.id,
    );
    scene.groups = plate_groups(&sub.plates, &sub.blocks);
    scene
}

/// The name a block shows: a factor graph's variable its own (θ, y),
/// anything else its kind's (ADR-0022).
fn display_name<'a>(block: &'a Block, resolved: Option<&BlockPorts<'a>>) -> &'a str {
    match block.params.get("name") {
        Some(n)
            if !n.trim().is_empty() && resolved.is_some_and(|p| p.role == Some(Role::Variable)) =>
        {
            n.as_str()
        }
        _ => resolved
            .map(|p| p.name)
            .unwrap_or_else(|| block.kind.as_str()),
    }
}

/// A block's caption (ADR-0024 §6): its kind's template with each
/// `{name}` hole filled — a wired port of that name shows the block at
/// the wire's other end (a boundary pseudo-block its port's name), else
/// the parameter's value or its default; a hole naming neither is `?`.
fn caption_for(
    block: &Block,
    resolved: Option<&BlockPorts>,
    blocks: &[Block],
    wires: &[Wire],
    flow: &Flow,
    libs: &[FlowLibrary],
) -> Option<String> {
    let template = resolved?.caption?;
    let params = resolved.map(|p| p.params).unwrap_or(&[]);
    let hole = |name: &str| -> String {
        let other = wires.iter().find_map(|w| {
            if w.from_block == block.id && w.from_port == name {
                Some(w.to_block.as_str())
            } else if w.to_block == block.id && w.to_port == name {
                Some(w.from_block.as_str())
            } else {
                None
            }
        });
        if let Some(id) = other {
            if let Some(port) = id.strip_prefix(BOUNDARY) {
                return port.to_string();
            }
            if let Some(b) = blocks.iter().find(|b| b.id == id) {
                return display_name(b, flow.ports_of(libs, b).as_ref()).to_string();
            }
        }
        block
            .params
            .get(name)
            .cloned()
            .or_else(|| {
                params
                    .iter()
                    .find(|p| p.name == name)
                    .map(|p| p.default.clone())
            })
            .unwrap_or_else(|| "?".into())
    };
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        match rest[open..].find('}') {
            Some(close) => {
                out.push_str(&hole(&rest[open + 1..open + close]));
                rest = &rest[open + close + 1..];
            }
            None => {
                rest = &rest[open..];
                break;
            }
        }
    }
    out.push_str(rest);
    Some(out)
}

/// A port's place once its block is mirrored (left to right, in its own
/// frame) and then turned clockwise by quarter turns (ADR-0024 §5).
/// Offsets run left to right along top and bottom, top to bottom along
/// the sides — so a turn maps top to right at the same offset, right to
/// bottom reversed, bottom to left, left to top reversed.
fn turned(side: &'static str, offset: f32, turn: u8, mirror: bool) -> (&'static str, f32) {
    let (mut side, mut offset) = (side, offset);
    if mirror {
        (side, offset) = match side {
            "left" => ("right", offset),
            "right" => ("left", offset),
            other => (other, 1.0 - offset),
        };
    }
    for _ in 0..turn % 4 {
        (side, offset) = match side {
            "top" => ("right", offset),
            "right" => ("bottom", 1.0 - offset),
            "bottom" => ("left", offset),
            _ => ("top", 1.0 - offset),
        };
    }
    (side, offset)
}

/// The library a document is written in: the first block — at the root,
/// else inside a subflow — whose kind names a known library. `None` for
/// an empty flow (the palette then starts on the first library).
fn document_library(flow: &Flow, libs: &[FlowLibrary]) -> Option<usize> {
    flow.blocks
        .iter()
        .chain(flow.subflows.iter().flat_map(|s| s.blocks.iter()))
        .find_map(|b| {
            let (lib, _) = b.kind.split_once('/')?;
            libs.iter().position(|l| l.id == lib)
        })
}

/// The role a new subsystem takes from the palette's library (ADR-0022
/// stage C): in a factor-graph library (one whose kinds have roles) a
/// subsystem is one factor; elsewhere it stays outside the rule.
fn subsystem_role(lib: Option<&FlowLibrary>) -> Option<Role> {
    lib.is_some_and(|l| l.blocks.iter().any(|k| k.role.is_some()))
        .then_some(Role::Factor)
}

/// Where a port sits when no symbol anchors it (ADR-0024): inputs on
/// the left, outputs on the right — dataflow reads left to right. Pins
/// (ADR-0020) alternate left and right, so a two-pin part (a resistor, a
/// spring) lies in its circuit's line instead of hanging both pins off
/// its top. A factor's first channel is the variable it generates and
/// leaves on the right; its parameters come in from the left
/// (ADR-0022). A variable's one pin rides its top.
fn default_side(direction: &str, pin: usize, pins: usize, role: Option<Role>) -> &'static str {
    match (direction, role) {
        ("in", _) => "left",
        ("out", _) => "right",
        (_, Some(Role::Variable)) => "top",
        (_, Some(Role::Factor)) => {
            if pin == 0 {
                "right"
            } else {
                "left"
            }
        }
        _ if pins == 1 || pin.is_multiple_of(2) => "left",
        _ => "right",
    }
}

/// One block's appearance, for [`SceneBuilder::push`] — the shape the
/// root scope and an entered subflow share (ADR-0021 §4).
struct BlockOut<'a> {
    id: String,
    name: &'a str,
    kind: &'a str,
    color: &'static str,
    pos: [f32; 2],
    /// The block's quarter turns and mirror (ADR-0024 §5).
    turn: u8,
    mirror: bool,
    /// Its filled caption (ADR-0024 §6).
    caption: Option<String>,
    resolved: Option<BlockPorts<'a>>,
}

/// Builds a scope's scene — the root flow's or an entered subflow's;
/// the engine never learns which level it draws (ADR-0021 §4).
#[derive(Default)]
struct SceneBuilder<'a> {
    index: BTreeMap<String, usize>,
    nodes: Vec<OutNode<'a>>,
    ports: Vec<OutPort>,
}

impl<'a> SceneBuilder<'a> {
    /// One block: the node, and its ports. A kind's symbol (ADR-0024)
    /// sizes the block, draws it and anchors its pins; whatever it leaves
    /// open follows [`default_side`].
    fn push(&mut self, block: BlockOut<'a>) {
        let BlockOut {
            id,
            name,
            kind,
            color,
            pos,
            turn,
            mirror,
            caption,
            resolved,
        } = block;
        let i = self.nodes.len();
        self.index.insert(id.clone(), i);
        let symbol = resolved.as_ref().and_then(|p| p.symbol);
        // Every port with its direction and its place: the symbol's
        // anchor, or the default side (offset spread below).
        let mut ports: Vec<(&Port, &'static str, &'static str, Option<f32>)> = Vec::new();
        if let Some(s) = &resolved {
            let all = s
                .inputs
                .iter()
                .map(|p| (p, "in"))
                .chain(s.outputs.iter().map(|p| (p, "out")))
                .chain(s.connections.iter().map(|p| (p, "both")));
            let mut pin = 0;
            for (p, direction) in all {
                let anchor = symbol.and_then(|sym| sym.anchors.iter().find(|a| a.port == p.name));
                let (side, offset) = match anchor {
                    Some(a) => (a.side.as_str(), Some(a.offset)),
                    None => {
                        let side = default_side(direction, pin, s.connections.len(), s.role);
                        (side, None)
                    }
                };
                if direction == "both" {
                    pin += 1;
                }
                ports.push((p, direction, side, offset));
            }
        }
        let mut on: BTreeMap<&str, usize> = BTreeMap::new();
        for p in ports.iter().filter(|p| p.3.is_none()) {
            *on.entry(p.2).or_default() += 1;
        }
        let tallest = on.get("left").max(on.get("right")).copied().unwrap_or(0);
        // A symbol has its own size; a box is tall enough for its ports,
        // with a little room for the label. A factor graph's variable is
        // a circle, as on paper (ADR-0022): it has no behaviour, only the
        // one pin factors attach to.
        let variable = resolved
            .as_ref()
            .is_some_and(|p| p.role == Some(Role::Variable));
        let (shape, width, height) = if let Some(sym) = symbol {
            ("rect", sym.width / 2.0, sym.height / 2.0)
        } else if variable {
            ("circle", 14.0, 14.0)
        } else {
            (
                "rect",
                BLOCK_W.max(name.len() as f32 * 1.9),
                (10.0 + 7.0 * tallest as f32).max(22.0),
            )
        };
        // A turned block's box is the turned one (ADR-0024 §5).
        let (width, height) = if turn % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        };
        self.nodes.push(OutNode {
            id,
            label: name,
            kind,
            color,
            shape,
            width,
            height,
            pos,
            pinned: true, // the document (or the declaration) owns the positions
            symbol: symbol.map(|s| s.path.as_str()),
            turn: turn % 4,
            mirror,
            caption,
        });
        // Unanchored ports spread evenly along their side, in order.
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for (p, direction, side, offset) in ports {
            let offset = offset.unwrap_or_else(|| {
                let k = seen.entry(side).or_default();
                *k += 1;
                *k as f32 / (on[side] + 1) as f32
            });
            let (side, offset) = turned(side, offset, turn, mirror);
            self.ports.push(OutPort {
                node: i,
                name: p.name.clone(),
                side,
                offset,
                direction,
                color: port_color(&p.ty),
            });
        }
    }

    /// The wires: a wire between two pins is an equation, drawn without
    /// an arrowhead (ADR-0020). `scope` prefixes an inner issue's
    /// `about` ("amp/w1") — a wire of this scope is bad when an issue
    /// names it.
    fn edges(
        self,
        wires: &'a [Wire],
        is_pin: &dyn Fn(&str, &str) -> bool,
        factor_at_from: &dyn Fn(&Wire) -> Option<bool>,
        issues: &[Issue],
        scope: &str,
    ) -> OutScene<'a> {
        let bad_wire = |id: &str| issues.iter().any(|x| x.about == format!("{scope}{id}"));
        let edges = wires
            .iter()
            // A wire naming a gone block parses (validate reports it) — it
            // draws nothing here instead of panicking on the index.
            .filter_map(|w| {
                let (Some(&a), Some(&b)) = (
                    self.index.get(w.from_block.as_str()),
                    self.index.get(w.to_block.as_str()),
                ) else {
                    return None;
                };
                let mut directed =
                    !(is_pin(&w.from_block, &w.from_port) && is_pin(&w.to_block, &w.to_port));
                // A directed wire of a factor graph points the way its
                // messages travel: the head is drawn at `b`, so the ends
                // swap when that is the wire's `from`.
                let (mut a, mut b) = (a, b);
                let (mut a_port, mut b_port) = (&w.from_port, &w.to_port);
                if let Some((direction, factor_at_from)) = w.direction.zip(factor_at_from(w)) {
                    directed = true;
                    if factor_at_from == (direction == Direction::Absorbing) {
                        std::mem::swap(&mut a, &mut b);
                        std::mem::swap(&mut a_port, &mut b_port);
                    }
                }
                let color = bad_wire(&w.id).then_some("#e86b6a");
                Some(OutEdge {
                    id: &w.id,
                    a,
                    b,
                    directed,
                    a_port,
                    b_port,
                    route: OutRoute::Ortho {},
                    color,
                })
            })
            .collect();
        OutScene {
            nodes: self.nodes,
            edges,
            ports: self.ports,
            groups: Vec::new(),
        }
    }
}

use moonkale_ext_api::flow::Issue;

// ---- the eval channel ----------------------------------------------------

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ToJs<'a> {
    SetGraph {
        scene: OutScene<'a>,
    },
    Fit,
    Grid {
        spacing: u16,
    },
    /// The layered arrangement (the Layout button); the script answers
    /// with the harvested positions, like a drag's `moved`.
    HierLayout,
    Destroy,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct End {
    node: String,
    port: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum FromJs {
    Loaded,
    Ready,
    Error {
        message: String,
    },
    Select {
        nodes: Vec<String>,
        edges: Vec<String>,
    },
    Connect {
        from: End,
        to: End,
    },
    /// The engine's double-click on a node — entering a subsystem block
    /// opens its subflow (ADR-0021 §4). The engine says `dblclick`, not
    /// camelCase.
    #[serde(rename = "dblclick")]
    DblClick {
        id: String,
    },
    Moved {
        /// The nodes that moved — a drag-end names the dragged block,
        /// the Layout names every node.
        positions: BTreeMap<String, [f32; 2]>,
        #[serde(default)]
        unsnapped: bool,
    },
    Camera {
        #[serde(flatten)]
        camera: CanvasCamera,
    },
    Settled,
}

const SCRIPT: &str = r#"
// Handshake: messages sent before the host awaits are lost, so wait for
// the host's first message before sending anything.
await dioxus.recv();
const canvas = document.getElementById(ID + "-gl");
const overlay = document.getElementById(ID + "-ov");
if (!canvas || !overlay) { return; }
const failed = async (message) => {
    dioxus.send({ kind: "error", message });
    for (;;) { const m = await dioxus.recv(); if (m.kind === "destroy") return; }
};
let mod;
try {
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
try { probeGl && probeGl.getExtension("WEBGL_lose_context")?.loseContext(); } catch (_) {}
let view;
// Events pass through untouched: the engine builds the whole payload
// (a `moved` carries its positions, a `select` the first node's screen)
// because the host cannot call back into the view from inside an event
// — the engine holds its state borrow while emitting.
const onEvent = (ev) => { if (ev.kind !== "openBeside") dioxus.send(ev); };
try {
    const timeout = new Promise((_, rej) => setTimeout(() => rej(new Error("renderer did not start within 15s")), 15000));
    const prefer = /\bAndroid\b/.test(navigator.userAgent) && /\bwv\b/.test(navigator.userAgent) ? "gl" : null;
    view = await Promise.race([mod.create(canvas, overlay, onEvent, prefer), timeout]);
} catch (e) {
    return failed(String(e && e.message ? e.message : e));
}
view.set_interaction("edit"); // the flow surface is always an edit surface
const host = canvas.parentElement;
const ro = new ResizeObserver(() => {
    const r = host.getBoundingClientRect();
    // A lone block must leave room for its world-space parameter card.
    view.set_fit_scale_limit(Math.min(1, r.width / 612));
    if (r.width > 0 && r.height > 0) view.resize(r.width, r.height, window.devicePixelRatio || 1);
});
ro.observe(host);
window.moonkale = window.moonkale || {};
(window.moonkale.flowViews = window.moonkale.flowViews || {})[ID] = view;
const retheme = () => {
    const css = getComputedStyle(host);
    const v = (n) => css.getPropertyValue(n).trim();
    try { view.set_theme(v("--mk-graph-bg"), v("--mk-graph-label"), v("--mk-graph-label-hover")); } catch (_) {}
};
retheme();
const themeObserver = new MutationObserver(retheme);
themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
window.addEventListener("moonkale-theme", retheme);
for (;;) {
    const msg = await dioxus.recv();
    if (msg.kind === "selectLinked") { view.select_nodes(JSON.stringify(msg.nodes)); continue; }
    if (msg.kind === "setGraph") view.set_graph(JSON.stringify(msg.scene));
    else if (msg.kind === "fit") view.fit();
    else if (msg.kind === "grid") view.set_grid(msg.spacing);
    else if (msg.kind === "hierLayout") {
        view.hier_layout();
        // `node_positions()` answers a JSON string; the host expects a map.
        dioxus.send({ kind: "moved", positions: JSON.parse(view.node_positions()) });
    }
    else if (msg.kind === "destroy") {
        ro.disconnect(); themeObserver.disconnect(); window.removeEventListener("moonkale-theme", retheme);
        view.destroy(); if (window.moonkale.flowViews[ID] === view) delete window.moonkale.flowViews[ID]; break;
    }
}
"#;

#[component]
pub fn FlowPanel(ws: Workspace, node: CoreNodeId) -> Element {
    let Some(mut doc) = ws.document(node) else {
        return rsx! { div { class: "mk-editor-missing", "Document is not open." } };
    };
    let libs = ws.contrib.flow_libraries.read().clone();
    // A document that does not parse is shown as an error and never written
    // back: an empty canvas synced into it would replace the file (#11).
    let parsed = Flow::parse(&doc.peek().text);
    let mut broken: Signal<Option<String>> = use_signal(|| parsed.as_ref().err().cloned());
    let initial = parsed.unwrap_or_default();
    let mut flow: Signal<Flow> = use_signal(|| initial);
    let mut last_text = use_signal(|| doc.peek().text.clone());
    let mut error: Signal<Option<String>> = use_signal(|| None);
    let mut notice: Signal<Option<String>> = use_signal(|| None);
    // The palette's library: the reader's choice once made, else the one
    // the document already uses (a RxInfer flow opens on RxInfer, not
    // on whichever library registered first).
    let mut chosen_lib: Signal<Option<usize>> = use_signal(|| None);
    let mut selected: Signal<(Vec<String>, Vec<String>)> = use_signal(|| (Vec::new(), Vec::new()));
    let mut eval: Signal<Option<Eval>> = use_signal(|| None);
    let mut loaded = use_signal(|| false);
    // Undo (stage 7c, the parity list): the working copy before each
    // mutation, newest last; a new mutation empties the redo stack.
    // Snapshots are the document's own JSON — restoring one re-sends the
    // scene and the engine moves the pinned blocks back (their
    // coordinates are the document's).
    let mut undo_stack: Signal<Vec<String>> = use_signal(Vec::new);
    let mut redo_stack: Signal<Vec<String>> = use_signal(Vec::new);
    // Shared world-to-screen mapping; header gestures keep one undo snapshot.
    let mut camera = use_signal(CanvasCamera::default);
    let mut card_drag: Signal<Option<(String, [f64; 2])>> = use_signal(|| None);
    // The open scope's stack of subflow ids (ADR-0021 §4): the root at
    // `[]`, a subflow once entered. The scene, the mutators and the
    // palette all serve whichever scope is on top; the engine never
    // knows a level exists.
    let mut scope: Signal<Vec<String>> = use_signal(Vec::new);
    // The blocks entered to get there: a run names what is inside by them.
    let mut entered: Signal<Vec<String>> = use_signal(Vec::new);
    // One DOM id per panel: two split views show two flows at once, and
    // the canvas ids and `flowViews` key derive from it — a fixed id
    // made the second view draw into the first's canvas (the review's #6).
    let instance = use_signal(|| moonkale_ext_api::links::panel_instance(ws.content_panel(node)));
    let id = use_hook(|| moonkale_ext_api::links::panel_element_id("mk-flow", node));

    moonkale_ext_api::crash::use_effect(move || {
        let subject = ws.link_subject(&instance.read());
        if let Some(subject) = subject {
            if selected.peek().0 != subject.selection {
                selected.set((subject.selection.clone(), Vec::new()));
                if let Some(ev) = *eval.read() {
                    let _ = ev
                        .send(serde_json::json!({"kind":"selectLinked","nodes":subject.selection}));
                }
            }
        }
    });

    // What its messages need of the flow, made anew when one of these changes.
    let layout = use_memo(move || {
        let _ = (flow.read(), scope.read(), entered.read());
        let _ = ws.contrib.flow_libraries.read();
        crate::run::Layout::default()
    });
    // A running model's values on the blocks (WP-38).
    let runs = crate::run::use_runs(ws);
    let run_view = use_signal(crate::run::RunView::default);

    let mut fitted: Signal<Option<[f64; 4]>> = use_signal(|| None);
    let mut fitted_scope: Signal<Vec<String>> = use_signal(Vec::new);
    // LOD can remove a captured header before pointerup. Commit the last
    // visible position as one gesture, so a later header starts fresh.
    moonkale_ext_api::crash::use_effect(move || {
        let mapping = camera();
        let current = flow.read();
        let open = scope.read();
        let selection = selected.read();
        let drag = card_drag.read().clone();
        let Some((before, _)) = drag else {
            return;
        };
        let libs = ws.contrib.flow_libraries.read();
        let visible = selection
            .0
            .first()
            .and_then(|id| {
                let b = current.scope(&open)?.blocks.iter().find(|b| &b.id == id)?;
                let (_, k) = find_kind(&libs, &b.kind)?;
                Some(mapping.visible(
                    parameter_card_bounds(
                        b,
                        k.params.len() + if b.plate.is_some() { 4 } else { 1 },
                    ),
                    [100.0, 32.0],
                ))
            })
            .unwrap_or(false);
        let after = current.to_json();
        let moved_bounds = flow_scope_bounds(&current, &open);
        drop((current, open, selection, libs));
        if !visible {
            // This effect can run before the scene effect. Record the
            // gesture's envelope first so culling cannot trigger a refit.
            fitted.set(moved_bounds);
            card_drag.set(None);
            if before != after {
                push_undo(undo_stack, redo_stack, before);
            }
        }
    });

    // Mount the renderer from the host element's `onmounted` event.
    let mount = {
        let id = id.clone();
        move |_| {
            if eval.peek().is_some() {
                return;
            }
            let script = SCRIPT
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
            moonkale_ext_api::crash::spawn(async move {
                loop {
                    match rx.recv::<FromJs>().await {
                        Ok(FromJs::Loaded) => loaded.set(true),
                        Ok(FromJs::Ready) => {}
                        Ok(FromJs::Error { message }) => error.set(Some(message)),
                        Ok(FromJs::Select { nodes, edges }) => {
                            ws.select_linked(&instance.peek(), nodes.clone());
                            // An empty-canvas click pops a scope open
                            // (ADR-0021 §4) — the way out beside Escape.
                            if nodes.is_empty() && !scope.read().is_empty() {
                                scope.with_mut(|sc| {
                                    sc.pop();
                                });
                                selected.set((Vec::new(), Vec::new()));
                            } else {
                                selected.set((nodes, edges))
                            }
                        }
                        Ok(FromJs::DblClick { id }) => {
                            // A double-click on a subsystem block enters
                            // its subflow (ADR-0021 §4): the scene swaps,
                            // the breadcrumb names the stack.
                            let open = scope.read().clone();
                            let enters = flow
                                .read()
                                .scope(&open)
                                .and_then(|sc| {
                                    sc.blocks.iter().find(|b| b.id == id && b.subflow.is_some())
                                })
                                .and_then(|b| b.subflow.clone());
                            if let Some(sub) = enters {
                                if flow.read().subflow(&sub).is_some() {
                                    entered.with_mut(|blocks| {
                                        blocks.truncate(open.len());
                                        blocks.push(id);
                                    });
                                    scope.with_mut(|sc| sc.push(sub));
                                    selected.set((Vec::new(), Vec::new()));
                                    notice.set(None);
                                }
                            }
                        }
                        Ok(FromJs::Connect { from, to }) => {
                            // A connect that races a reload into a broken
                            // document is refused — the model never takes
                            // a wire it cannot write back (#11).
                            if broken.peek().is_some() {
                                continue;
                            }
                            // The wire types are checked against the
                            // libraries as they are *now* — a library
                            // enabled after this loop started must be
                            // found, and one disabled must not lend its
                            // ports to a connect (the review's #7).
                            let libs = ws.contrib.flow_libraries.read().clone();
                            let open = scope.read().clone();
                            let before = flow.read().to_json();
                            let (ok, why) = wire(&mut flow, &open, &libs, &from, &to);
                            if ok {
                                push_undo(undo_stack, redo_stack, before);
                                notice.set(None);
                                sync(&flow, &mut last_text, &mut doc, &broken);
                            } else {
                                // The gesture drew a wire; the model did
                                // not take it. The engine drops its own
                                // gesture wire (`end_wire`) — the canvas
                                // reverts without a scene push.
                                notice.set(Some(why));
                            }
                        }
                        Ok(FromJs::Moved {
                            positions,
                            unsnapped,
                        }) => {
                            // The Layout reply (and a drag) never lands in
                            // a broken document (#11, the review's #3).
                            if broken.peek().is_some() {
                                continue;
                            }
                            let open = scope.read().clone();
                            let before = flow.read().to_json();
                            flow.with_mut(|f| {
                                let _ = f.with_scope(&open, |blocks, _| {
                                    for b in blocks.iter_mut() {
                                        if let Some(p) = positions.get(&b.id) {
                                            let grid = if unsnapped {
                                                0
                                            } else {
                                                ws.settings.resolved.peek().editor.flow_grid
                                            };
                                            b.x = snap_position(p[0] as f64, grid);
                                            b.y = snap_position(p[1] as f64, grid);
                                        }
                                    }
                                });
                            });
                            push_undo(undo_stack, redo_stack, before);
                            sync(&flow, &mut last_text, &mut doc, &broken);
                        }
                        Ok(FromJs::Camera { camera: next }) => camera.set(next),
                        Ok(FromJs::Settled) => {}
                        Err(dioxus::document::EvalError::Serialization(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            let _ = ev.send(serde_json::json!({ "kind": "init" }));
            eval.set(Some(ev));
        }
    };
    use_drop(move || {
        if let Some(ev) = eval.peek().as_ref() {
            let _ = ev.send(ToJs::Destroy);
        }
    });

    // The scene goes out when the canvas is up, and again on every flow
    // or library change — the engine matches by id and keeps the live
    // positions, so nothing else is re-sent. This effect is the single
    // push path: the mutators below change `flow` and never push their
    // own scene (the review's #10 — every edit used to rebuild twice).
    // Reading the libraries here (not a copy from mount) also re-sends
    // when a library is enabled or disabled, so the ports follow (#7).
    // A scene that has grown beyond the fitted box refits — the
    // palette's grid and the Layout both reach past the default camera —
    // but wires and drags that stay inside never move the viewport
    // under the user.
    let eval_for_scene = eval;
    let loaded_for_scene = loaded;
    moonkale_ext_api::crash::use_effect(move || {
        let open = scope();
        if loaded_for_scene() {
            let libs = ws.contrib.flow_libraries.read().clone();
            push_graph(&eval_for_scene, &flow, &open, &libs);
            if let Some(ev) = eval_for_scene.peek().as_ref() {
                let _ = ev.send(ToJs::Grid {
                    spacing: ws.settings.resolved.read().editor.flow_grid,
                });
            }
            // The open scope's blocks bound the frame — entering a
            // scope refits by construction (its frame differs).
            let bounds = flow_scope_bounds(&flow.read(), &open);
            let scope_changed = *fitted_scope.peek() != open;
            if scope_changed {
                fitted.set(None);
                fitted_scope.set(open.clone());
            }
            let refit = match (bounds, fitted()) {
                (Some(b), Some(f)) => b[0] < f[0] || b[1] < f[1] || b[2] > f[2] || b[3] > f[3],
                (Some(_), None) => true,
                _ => false,
            };
            if refit {
                // Remember an expanded drag envelope without moving the
                // camera. Closing a culled gesture must not refit it back.
                fitted.set(bounds);
                if card_drag.peek().is_none() {
                    if let Some(ev) = eval_for_scene.peek().as_ref() {
                        let _ = ev.send(ToJs::Fit);
                    }
                }
            }
        }
    });

    // Document replaced from outside (reload): rebuild the flow. The
    // snapshots describe the previous document — both stacks empty.
    {
        moonkale_ext_api::crash::use_effect(move || {
            let text = doc.read().text.clone();
            if text == *last_text.peek() {
                return;
            }
            last_text.set(text.clone());
            undo_stack.write().clear();
            redo_stack.write().clear();
            card_drag.set(None);
            // The selection names blocks of the *old* document; keeping it
            // let Delete act on a stale view (#11, the review's #3).
            selected.set((Vec::new(), Vec::new()));
            scope.set(Vec::new());
            match Flow::parse(&text) {
                Ok(f) => {
                    broken.set(None);
                    flow.set(f);
                }
                Err(e) => broken.set(Some(e)),
            }
        });
    }

    // Going broken unmounts the canvas div; coming back mounts a *new*
    // div. The old renderer still points at the old elements, and the
    // mount guard would refuse a second init — the new canvas would stay
    // blank (the review's #5). Tear the eval down on the way into
    // broken; the fresh div then mounts a fresh renderer.
    {
        moonkale_ext_api::crash::use_effect(move || {
            if broken().is_some() {
                if let Some(ev) = eval.peek().as_ref() {
                    let _ = ev.send(ToJs::Destroy);
                }
                eval.set(None);
                loaded.set(false);
                fitted.set(None);
            }
        });
    }

    let issues_now = validate(&flow.read(), &libs);
    let dirty = doc.read().dirty();
    let save = move |_| {
        moonkale_ext_api::crash::spawn(async move {
            match ws.save(node).await {
                Ok(()) => error.set(None),
                Err(e) => error.set(Some(e.to_string())),
            }
        });
    };

    // Codegen: every library with a generator and at least one block in use.
    let flow_for_gen = flow.read().clone();
    let generators: Vec<FlowLibrary> = libs
        .iter()
        .filter(|_| broken.read().is_none())
        .filter(|l| {
            l.codegen.is_some()
                && flow_for_gen
                    .blocks
                    .iter()
                    .any(|b| b.kind.starts_with(&format!("{}/", l.id)))
        })
        .cloned()
        .collect();
    let generate = move |lib: FlowLibrary, then_run: bool| {
        let flow = flow.peek().clone();
        moonkale_ext_api::crash::spawn(async move {
            let Some(gen) = lib.codegen else { return };
            match gen(&flow, &lib) {
                Ok(out) => {
                    let (source, dir) = {
                        let d = doc.peek();
                        let dir = d
                            .node
                            .native_key
                            .rsplit_once('/')
                            .map(|(d, _)| d.to_string())
                            .unwrap_or_default();
                        (d.node.source.clone(), dir)
                    };
                    let rel = if dir.is_empty() {
                        out.file_name.clone()
                    } else {
                        format!("{dir}/{}", out.file_name)
                    };
                    let cwd = crate::start::folder(&source, &dir);
                    let mut ws = ws;
                    // Overwrite if it exists, else create.
                    let result = match ws.node_at_path(&source, &rel).await {
                        Some(existing) => {
                            let Some(src) = ws.source(&source) else {
                                return;
                            };
                            // P-227: query/listing versions are metadata hints;
                            // only fetched content versions authorize a write.
                            match src.fetch_text(existing.id).await {
                                Ok((text, version)) => src
                                    .apply(moonkale_core::Transaction::write_text(
                                        existing.id,
                                        version,
                                        moonkale_core::TextPatch::whole(
                                            &out.text,
                                            text.chars().count(),
                                        ),
                                    ))
                                    .await
                                    .and_then(|applied| match applied.first_error() {
                                        Some(error) => Err(error.clone()),
                                        None => Ok(existing),
                                    })
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            }
                        }
                        None => {
                            let root = ws.source(&source).map(|s| s.descriptor().root);
                            match root {
                                Some(root) => ws
                                    .create_text(&source, root, &rel, &out.text)
                                    .await
                                    .map_err(|e| e.to_string()),
                                None => Err("source gone".into()),
                            }
                        }
                    };
                    match result {
                        Ok(n) => {
                            let _ = ws.reload(n.id).await;
                            // A run asks on the flow, which stays in front.
                            if !then_run {
                                let _ = ws.open_node(n.clone()).await;
                            }
                            ws.set_status(t!(
                                ws,
                                L,
                                "flow-generated",
                                file = rel.clone(),
                                run = out.run_hint.clone()
                            ));
                            if then_run {
                                let mut shadowed = false;
                                for name in crate::start::shadows(&out.run_hint) {
                                    let beside = if dir.is_empty() {
                                        name
                                    } else {
                                        format!("{dir}/{name}")
                                    };
                                    shadowed |= ws.node_at_path(&source, &beside).await.is_some();
                                }
                                match cwd {
                                    Some(cwd)
                                        if !shadowed
                                            && crate::start::is_folder(&cwd)
                                            && crate::start::is_plain(&out.run_hint)
                                            && crate::start::is_plain(&out.file_name) =>
                                    {
                                        crate::start::Launches::of(ws).ask(
                                            node,
                                            Some(crate::start::Ready {
                                                dir: cwd,
                                                file: out.file_name.clone(),
                                                command: out.run_hint.clone(),
                                                node: n,
                                            }),
                                        )
                                    }
                                    _ => error.set(Some(t!(ws, L, "flow-start-unsafe"))),
                                }
                            }
                        }
                        Err(e) => error.set(Some(format!("codegen: {e}"))),
                    }
                }
                Err(e) => error.set(Some(format!("codegen: {e}"))),
            }
        });
    };

    moonkale_ext_api::crash::use_effect({
        let libraries = generators.clone();
        move || {
            if matches!(
                ws.shell.commands.read().1,
                Some(moonkale_ext_api::Command::RunDocument)
            ) && *ws.docs.active.peek() == Some(node)
            {
                if let Some(lib) = libraries.iter().find(|lib| lib.codegen.is_some()) {
                    generate(lib.clone(), false);
                }
            }
        }
    });

    // A palette pick adds a block on a 3-column grid, as before. The
    // kinds resolve against the libraries as they are now, so a library
    // enabled after the panel opened is addable (the review's #7).
    let add_block = move |kind: String| {
        // Never against a broken document (#11): the model must not
        // hold an edit it refuses to write back.
        if broken.peek().is_some() {
            return;
        }
        let libs = ws.contrib.flow_libraries.read().clone();
        let Some((lib, k)) = find_kind(&libs, &kind) else {
            return;
        };
        let open = scope.read().clone();
        let (col, row) = flow
            .read()
            .scope(&open)
            .map(|sc| free_slot(sc.blocks))
            .unwrap_or((0.0, 0.0));
        let params: BTreeMap<String, String> = k
            .params
            .iter()
            .map(|p| (p.name.clone(), p.default.clone()))
            .collect();
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            let _ = f.with_scope(&open, |blocks, _| {
                blocks.push(Block {
                    id: format!(
                        "{}-{}",
                        k.id,
                        &uuid::Uuid::new_v4().simple().to_string()[..6]
                    ),
                    kind: format!("{}/{}", lib.id, k.id),
                    x: snap_position(
                        30.0 + col * 165.0,
                        ws.settings.resolved.peek().editor.flow_grid,
                    ),
                    y: snap_position(
                        30.0 + row * 170.0,
                        ws.settings.resolved.peek().editor.flow_grid,
                    ),
                    params: params.clone(),
                    subflow: None, // a palette block is a library block
                    mirror: false,
                    turn: 0,
                    plate: None,
                });
            });
        });
        push_undo(undo_stack, redo_stack, before);
        notice.set(None);
        sync(&flow, &mut last_text, &mut doc, &broken);
        // No scene push — the flow change re-runs the scene effect.
    };

    // The palette's Subsystem button creates a subflow and a block
    // referencing it (ADR-0021 stage B): an empty subflow you enter
    // (double-click the block) and fill. Declaring boundary ports is
    // its own UX, deliberately not decided by the ADR — today the
    // declaration is written in the file.
    let create_subflow = move |_| {
        if broken.peek().is_some() {
            return;
        }
        let open = scope.read().clone();
        let n = flow.read().subflows.len();
        let placed = flow
            .read()
            .scope(&open)
            .map(|sc| sc.blocks.len())
            .unwrap_or(0);
        let (col, row) = ((placed % 3) as f64, (placed / 3) as f64);
        let suffix = uuid::Uuid::new_v4().simple().to_string()[..6].to_string();
        // The library the palette shows decides the role, the same
        // choice the palette itself makes.
        let role = {
            let libs = ws.contrib.flow_libraries.read();
            let current = chosen_lib
                .peek()
                .filter(|i| *i < libs.len())
                .or_else(|| document_library(&flow.read(), &libs))
                .unwrap_or(0);
            subsystem_role(libs.get(current))
        };
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            f.subflows.push(Subflow {
                id: format!("subflow-{suffix}"),
                name: format!("Subsystem {}", n + 1),
                role,
                ..Default::default()
            });
            let _ = f.with_scope(&open, |blocks, _| {
                blocks.push(Block {
                    id: format!("subsystem-{suffix}"),
                    kind: "subflow".into(),
                    x: snap_position(
                        30.0 + col * 165.0,
                        ws.settings.resolved.peek().editor.flow_grid,
                    ),
                    y: snap_position(
                        30.0 + row * 170.0,
                        ws.settings.resolved.peek().editor.flow_grid,
                    ),
                    params: Default::default(),
                    subflow: Some(format!("subflow-{suffix}")),
                    mirror: false,
                    turn: 0,
                    plate: None,
                });
            });
        });
        push_undo(undo_stack, redo_stack, before);
        notice.set(None);
        sync(&flow, &mut last_text, &mut doc, &broken);
        // No scene push — the flow change re-runs the scene effect.
    };

    // The parameter editor writes one parameter of the selected block.
    let set_param = move |(bid, name, value): (String, String, String)| {
        if broken.peek().is_some() {
            return; // #11: a broken document is never written
        }
        let open = scope.read().clone();
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            let _ = f.with_scope(&open, |blocks, _| {
                if let Some(b) = blocks.iter_mut().find(|b| b.id == bid) {
                    b.params.insert(name.clone(), value.clone());
                }
            });
        });
        push_undo(undo_stack, redo_stack, before);
        sync(&flow, &mut last_text, &mut doc, &broken);
    };

    // Plates (ADR-0032 §1): the selection goes into a new plate, nested
    // in the plate the blocks share; a block leaves for its plate's
    // parent; a plate's index and size are edited in place. Each is
    // one undo step, and a plate nothing is in any more goes.
    let edit_plates = move |(op, ids): (PlateOp, Vec<String>)| {
        if broken.peek().is_some() {
            return;
        }
        let open = scope.read().clone();
        let before = flow.read().to_json();
        let mut refused: Option<String> = None;
        flow.with_mut(|f| {
            let _ = f.with_scope_plates(&open, |blocks, _, plates| {
                match apply_plate_op(&op, &ids, blocks, plates) {
                    Ok(()) => {}
                    Err(why) => refused = Some(why),
                }
            });
        });
        notice.set(refused);
        if flow.read().to_json() != before {
            push_undo(undo_stack, redo_stack, before);
            sync(&flow, &mut last_text, &mut doc, &broken);
        }
    };

    // R turns the given blocks a quarter clockwise, M mirrors them left
    // to right as seen (ADR-0024 §5) — one undo step each.
    let mut reorient = move |(ids, mirror): (Vec<String>, bool)| {
        if broken.peek().is_some() || ids.is_empty() {
            return;
        }
        let open = scope.read().clone();
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            let _ = f.with_scope(&open, |blocks, _| {
                for b in blocks.iter_mut().filter(|b| ids.contains(&b.id)) {
                    if mirror {
                        b.flip();
                    } else {
                        b.rotate();
                    }
                }
            });
        });
        if flow.read().to_json() != before {
            push_undo(undo_stack, redo_stack, before);
            sync(&flow, &mut last_text, &mut doc, &broken);
        }
    };

    // The direction of one wire (ADR-0022, amendment); `None` is both.
    let set_direction = move |(id, direction): (String, Option<Direction>)| {
        if broken.peek().is_some() {
            return;
        }
        let open = scope.read().clone();
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            let _ = f.with_scope(&open, |_, wires| {
                if let Some(w) = wires.iter_mut().find(|w| w.id == id) {
                    w.direction = direction;
                }
            });
        });
        if flow.read().to_json() != before {
            push_undo(undo_stack, redo_stack, before);
            sync(&flow, &mut last_text, &mut doc, &broken);
        }
    };

    // Delete removes the selected blocks and wires (the engine only
    // reports the selection; the model is the panel's to mutate).
    let mut delete_selected = move |_| {
        // #11: a stale selection against a broken document must not
        // reach the file — this is the exact path that lost data.
        if broken.peek().is_some() {
            return;
        }
        let (nodes, wires) = selected.read().clone();
        if nodes.is_empty() && wires.is_empty() {
            return;
        }
        let open = scope.read().clone();
        let before = flow.read().to_json();
        flow.with_mut(|f| {
            let _ = f.with_scope(&open, |blocks, scope_wires| {
                blocks.retain(|b| !nodes.contains(&b.id));
                scope_wires.retain(|w| {
                    !wires.contains(&w.id)
                        && !nodes.contains(&w.from_block)
                        && !nodes.contains(&w.to_block)
                });
            });
        });
        push_undo(undo_stack, redo_stack, before);
        selected.set((Vec::new(), Vec::new()));
        notice.set(None);
        sync(&flow, &mut last_text, &mut doc, &broken);
    };

    // Undo restores the last snapshot (Ctrl+Z), redo the one undone
    // (Ctrl+Y / Ctrl+Shift+Z). A restore changes `flow`, so the scene
    // effect re-sends it; the engine moves the pinned blocks to the
    // restored coordinates.
    let mut undo = move |_| {
        if broken.peek().is_some() {
            return; // #11: a broken document is never written
        }
        let Some(prev) = undo_stack.read().last().cloned() else {
            return;
        };
        let cur = flow.read().to_json();
        let Ok(f) = Flow::parse(&prev) else {
            return;
        };
        undo_stack.with_mut(|u| {
            u.pop();
        });
        redo_stack.with_mut(|r| r.push(cur));
        flow.set(f);
        // A snapshot is the whole document; a scope the restored
        // document no longer holds (its subflow was deleted) pops off
        // the stack (ADR-0021 §4).
        let mut open = scope.read().clone();
        {
            let f = flow.read();
            while !open.is_empty() && f.scope(&open).is_none() {
                open.pop();
            }
        }
        // Keep the host selection consistent with the engine's id-preserving
        // scene swap, dropping only instances absent from the restored scope.
        let keep = flow.peek().scope(&open).map(|sc| {
            (
                sc.blocks.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
                sc.wires.iter().map(|w| w.id.clone()).collect::<Vec<_>>(),
            )
        });
        selected.with_mut(|(nodes, edges)| {
            nodes.retain(|id| keep.as_ref().is_some_and(|(ids, _)| ids.contains(id)));
            edges.retain(|id| keep.as_ref().is_some_and(|(_, ids)| ids.contains(id)));
        });
        scope.set(open);
        notice.set(None);
        sync(&flow, &mut last_text, &mut doc, &broken);
    };
    let mut redo = move |_| {
        if broken.peek().is_some() {
            return; // #11: a broken document is never written
        }
        let Some(next) = redo_stack.read().last().cloned() else {
            return;
        };
        let cur = flow.read().to_json();
        let Ok(f) = Flow::parse(&next) else {
            return;
        };
        redo_stack.with_mut(|r| {
            r.pop();
        });
        undo_stack.with_mut(|u| u.push(cur));
        flow.set(f);
        let mut open = scope.read().clone();
        {
            let f = flow.read();
            while !open.is_empty() && f.scope(&open).is_none() {
                open.pop();
            }
        }
        // Keep the host selection consistent with the engine's id-preserving
        // scene swap, dropping only instances absent from the restored scope.
        let keep = flow.peek().scope(&open).map(|sc| {
            (
                sc.blocks.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
                sc.wires.iter().map(|w| w.id.clone()).collect::<Vec<_>>(),
            )
        });
        selected.with_mut(|(nodes, edges)| {
            nodes.retain(|id| keep.as_ref().is_some_and(|(ids, _)| ids.contains(id)));
            edges.retain(|id| keep.as_ref().is_some_and(|(_, ids)| ids.contains(id)));
        });
        scope.set(open);
        notice.set(None);
        sync(&flow, &mut last_text, &mut doc, &broken);
    };

    // The selected block's parameters (spec 031 §7: one editor for the
    // selected node, not a component per block).
    let (sel_blocks, sel_wires) = selected.read().clone();
    // One selected wire that can take a direction: its id and direction.
    let sel_direction = match (&sel_blocks[..], &sel_wires[..]) {
        ([], [id]) => {
            let f = flow.read();
            let open = scope.read();
            let sub = open.last().and_then(|sid| f.subflow(sid));
            sub.map_or(&f.wires, |s| &s.wires)
                .iter()
                .find(|w| w.id == *id && directed_end(&f, &libs, sub, w).is_some())
                .map(|w| (w.id.clone(), w.direction))
        }
        _ => None,
    };
    let sel_block = sel_blocks.first().and_then(|id| {
        let open = scope.read().clone();
        flow.read()
            .scope(&open)
            .and_then(|sc| sc.blocks.iter().find(|b| b.id == *id).cloned())
    });
    let sel_kind = sel_block
        .as_ref()
        .and_then(|b| find_kind(&libs, &b.kind).map(|(_, k)| k.clone()));

    rsx! {
            moonkale_ext_api::Stylesheet { href: CSS }
            div {
                class: "mk-flow",
                // Delete/Backspace remove the selection — never while a field
                // has the focus (spec 001); Ctrl/Meta combos bubble (Ctrl+S).
                // Undo (Ctrl+Z) and redo (Ctrl+Y, Ctrl+Shift+Z) restore the
                // last snapshot; the field editor stops its own Z/Y (below).
                onkeydown: moonkale_ext_api::crash::event(move |e: dioxus::prelude::KeyboardEvent| {
                    if moonkale_ext_api::keys::primary(&e.modifiers())
                        && e.key() == Key::Character("s".into())
                    {
                        e.prevent_default();
                        e.stop_propagation();
                        save(());
                    } else if moonkale_ext_api::keys::primary(&e.modifiers()) {
                        let shift = e.modifiers().shift();
                        match e.key() {
                            Key::Character(c) if c.eq_ignore_ascii_case("z") => {
                                e.prevent_default();
                                e.stop_propagation();
                                if shift { redo(()) } else { undo(()) }
                            }
                            Key::Character(c) if c.eq_ignore_ascii_case("y") => {
                                e.prevent_default();
                                e.stop_propagation();
                                redo(());
                            }
                            _ => {}
                        }
                    } else if e.key() == Key::Escape {
                        // The way out of a subflow, beside the empty-canvas
                        // click (ADR-0021 §4).
                        if !scope.read().is_empty() {
                            scope.with_mut(|sc| {
                                sc.pop();
                            });
                            selected.set((Vec::new(), Vec::new()));
                        }
                    } else if matches!(e.key(), Key::Character(ref c) if c.eq_ignore_ascii_case("r") || c.eq_ignore_ascii_case("m"))
                        && !e.modifiers().alt()
                    {
                        // R turns, M mirrors the selected blocks (ADR-0024 §5).
                        let mirror = matches!(e.key(), Key::Character(ref c) if c.eq_ignore_ascii_case("m"));
                        let ids = selected.read().0.clone();
                        if !ids.is_empty() {
                            e.prevent_default();
                            reorient((ids, mirror));
                        }
                    } else if matches!(e.key(), Key::Delete | Key::Backspace) {
                        // The editor stops its own keys (below), so a key
                        // that reaches the root is aimed at the canvas.
                        e.prevent_default();
                        delete_selected(());
                    }
                }),
                div { class: "mk-editor-toolbar",
                    span { class: "mk-editor-path",
                        "{doc.read().node.native_key}",
                        // The breadcrumb of an open scope stack
                        // (ADR-0021 §4): parent / sub_1 / …
                        for sid in scope.read().iter() {
                            { if let Some(sub) = flow.read().subflow(sid) { format!(" / {}", sub.name) } else { String::new() } }
                        }
                    }
                    if dirty { span { class: "mk-editor-dirty", title: t!(ws, L, "flow-unsaved"), "●" } }
                    span { class: "mk-editor-spacer" }
                    span { class: "mk-flow-status", "data-blocks": "{flow.read().scope(&scope.read()).map(|sc| sc.blocks.len()).unwrap_or(0)}", "data-wires": "{flow.read().scope(&scope.read()).map(|sc| sc.wires.len()).unwrap_or(0)}", "data-issues": "{issues_now.len()}",
                        {t!(ws, L, "flow-counts", blocks = flow.read().blocks.len(), wires = flow.read().wires.len())}
                        if !issues_now.is_empty() { span { class: "mk-flow-issues", title: "{issues_now.iter().map(|i| i.message.clone()).collect::<Vec<_>>().join(\"\\n\")}", {t!(ws, L, "flow-issues", n = issues_now.len())} } }
                    }
                moonkale_ext_api::icons::ToolbarActions {
                        primary: rsx! { moonkale_ext_api::icons::IconButton {
                        icon: "save",
                        label: t!(ws, L, "flow-save"),
                        command: "file.save".to_string(),
                        disabled: !dirty || broken.read().is_some(),
                        onclick: moonkale_ext_api::crash::event(move |_| save(())),
                    } },
    label { title: t!(ws, L, "flow-grid-title"),
                        {t!(ws, L, "flow-grid")}
                        input { r#type: "number", min: "0", max: "128", step: "4",
                            style: "width:4em",
                            value: "{ws.settings.resolved.read().editor.flow_grid}",
                            onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| { if let Ok(n) = e.value().parse::<u16>() {
                                ws.update_settings_in(moonkale_ext_api::SettingsTarget::User, move |f| f.editor.flow_grid = Some(n));
                            } }
                        )}
                    }
                    if let Some((wid, direction)) = sel_direction.clone() {
                        label { title: t!(ws, L, "flow-direction-title"),
                            {t!(ws, L, "flow-direction")}
                            select { class: "mk-input mk-flow-direction",
                                onchange: moonkale_ext_api::crash::event({
                                    let mut set_direction = set_direction;
                                    move |e: dioxus::prelude::FormEvent| set_direction((wid.clone(), match e.value().as_str() {
                                        "emitting" => Some(Direction::Emitting),
                                        "absorbing" => Some(Direction::Absorbing),
                                        _ => None,
                                    }))
                                }),
                                option { value: "both", selected: direction.is_none(), {t!(ws, L, "flow-direction-both")} }
                                option { value: "emitting", selected: direction == Some(Direction::Emitting), {t!(ws, L, "flow-direction-emitting")} }
                                option { value: "absorbing", selected: direction == Some(Direction::Absorbing), {t!(ws, L, "flow-direction-absorbing")} }
                            }
                        }
                    }
                    if let Some(n) = notice() { span { class: "mk-flow-notice", "{n}" } }

                    for lib in generators {
                        // The button names the library, not just the language —
                        // two Julia libraries must not read as one button.
                        button { key: "{lib.id}", class: "mk-btn mk-flow-generate", onclick: moonkale_ext_api::crash::event({ let lib = lib.clone(); move |_| generate(lib.clone(), false) }), title: t!(ws, L, "flow-generate-title", language = lib.name), {t!(ws, L, "flow-generate", language = lib.name)} }
                        if crate::start::may_run(ws, &doc.peek().node.source) {
                            button { key: "run-{lib.id}", class: "mk-btn mk-flow-start-ask", onclick: moonkale_ext_api::crash::event({ let lib = lib.clone(); move |_| generate(lib.clone(), true) }), title: t!(ws, L, "flow-run-model-title", language = lib.name), {t!(ws, L, "flow-run-button", language = lib.name)} }
                        }
                    }
                    // While broken there is nothing to arrange, fit or save —
                    // only Reload leads out (the review's #3: the toolbar
                    // must not offer edits the model refuses to write).
                    // Symbols, with their description on hover (ADR-0027);
                    // Generate keeps its words, the panel's primary action.
                    moonkale_ext_api::icons::IconButton {
                        icon: "layout",
                        label: t!(ws, L, "flow-layout"),
                        description: t!(ws, L, "flow-layout-title"),
                        disabled: broken.read().is_some(),
                        onclick: moonkale_ext_api::crash::event(move |_| { if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(ToJs::HierLayout); } }),
                    }
                    moonkale_ext_api::icons::IconButton {
                        icon: "fit",
                        label: t!(ws, L, "flow-fit"),
                        description: t!(ws, L, "flow-fit-title"),
                        disabled: broken.read().is_some(),
                        onclick: moonkale_ext_api::crash::event(move |_| { if let Some(ev) = eval.peek().as_ref() { let _ = ev.send(ToJs::Fit); } }),
                    }

                    moonkale_ext_api::icons::IconButton {
                        icon: "reload",
                        label: t!(ws, L, "flow-reload"),
                        description: t!(ws, L, "flow-reload-title"),
                        class: "mk-flow-reload".to_string(),
                        onclick: moonkale_ext_api::crash::event(move |_| { moonkale_ext_api::crash::spawn(async move { if let Err(e) = ws.reload(node).await { error.set(Some(e.to_string())); } }); }),
                    }
                    moonkale_ext_api::icons::PanelSettingsButton {}

                    }
                }
                if broken().is_none() {
                    crate::start::StartBar { ws, flow: node, view: run_view }
                    crate::run::RunBar { ws, flow, version: runs, view: run_view, node, inside: entered.read().iter().take(scope.read().len()).cloned().collect::<Vec<_>>(), selected: selected(), layout: layout() }
                }
                if let Some(e) = error() { div { class: "mk-editor-error", "{e}" } }
                if let Some(why) = broken() {
                    div { class: "mk-editor-error mk-flow-broken", role: "alert", {t!(ws, L, "flow-broken", error = why)} }
                } else {
                    div { class: "mk-flow-body",
                        // Each palette button carries its own handler with
                        // the kind captured in the closure — no DOM reading,
                        // which on desktop and Android (native handlers,
                        // outside wasm) crashed on `web_sys::window()` (the
                        // review's #1). The buttons are keyed: the delegated
                        // double fire of the stage 7b quirk (P-167)
                        // came from unkeyed list items borrowing the first
                        // item's listener.
                        div {
                            class: "mk-flow-palette",
                            if libs.is_empty() {
                                p { class: "mk-muted", {t!(ws, L, "flow-no-libraries")} }
                            } else {
                                {
                                    let current = chosen_lib()
                                        .filter(|i| *i < libs.len())
                                        .or_else(|| document_library(&flow.read(), &libs))
                                        .unwrap_or(0);
                                    rsx! {
                                        if libs.len() > 1 {
                                            select { class: "mk-input", onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| chosen_lib.set(e.value().parse().ok())),
                                                for (i, l) in libs.iter().enumerate() { option { value: "{i}", selected: i == current, "{l.name}" } }
                                            }
                                        }
                                    }
                                }
                                {
                                    let current = chosen_lib()
                                        .filter(|i| *i < libs.len())
                                        .or_else(|| document_library(&flow.read(), &libs))
                                        .unwrap_or(0);
                                    let lib = libs.get(current).or(libs.first()).cloned();
                                    rsx! {
                                        if let Some(lib) = lib {
                                            div { class: "mk-flow-palette-title", "{lib.name}" }
                                            {
                                                let mut cats: Vec<&str> = lib.blocks.iter().map(|b| b.category.as_str()).collect();
                                                cats.dedup();
                                                rsx! {
                                                    for cat in cats {
                                                        div { key: "{cat}", class: "mk-flow-palette-cat", "{cat}" }
                                                        for b in lib.blocks.iter().filter(|b| b.category == cat) {
                                                            {
                                                                let kind = format!("{}/{}", lib.id, b.id);
                                                                rsx! {
                                                                    button { key: "{kind}",
                                                                        "data-kind": "{kind}",
                                                                        class: "mk-flow-palette-block",
                                                                        title: "{b.description}",
                                                                        onclick: moonkale_ext_api::crash::event({
                                                                            let mut add_block = add_block;
                                                                            let kind = kind.clone();
                                                                            move |_| add_block(kind.clone())
                                                                        }),
                                                                        "{b.name}"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            // The built-in palette entry: a subsystem,
                            // whatever libraries are enabled (ADR-0021 B).
                            button {
                                class: "mk-flow-palette-block mk-flow-subsystem",
                                title: t!(ws, L, "flow-subsystem-title"),
                                onclick: moonkale_ext_api::crash::event({
                                    let mut create_subflow = create_subflow;
                                    move |_| create_subflow(())
                                }),
                                {t!(ws, L, "flow-subsystem")}
                            }
                        }
                        div {
                            class: "mk-flow-canvas",
                            onmounted: moonkale_ext_api::crash::event({ let mut mount = mount; move |e: dioxus::prelude::MountedEvent| mount(e) }),
                            canvas { id: "{id}-gl", class: "mk-flow-gl" }
                            // The overlay is where clicks land (it sits on
                            // top) and takes the focus for the panel's keys.
                            canvas { id: "{id}-ov", class: "mk-flow-ov", tabindex: "0" }
                            CanvasLayer { camera: camera(),
                            crate::run::RunValues { ws, flow, version: runs, view: run_view, node, inside: entered.read().iter().take(scope.read().len()).cloned().collect::<Vec<_>>(), selected: selected(), layout: layout() }
                            if let (Some(b), Some(k)) = (sel_block.as_ref(), sel_kind.as_ref()) {
                                CanvasItem { camera: camera(), bounds: parameter_card_bounds(b, k.params.len() + if b.plate.is_some() { 3 } else { 1 }),
                                div {
                                    class: "mk-flow-props",
                                    // Keys typed into a parameter field must not
                                    // reach the panel (Delete/Backspace remove the
                                    // selection); nor do the field's own Z/Y — a
                                    // field's Ctrl+Z is its text undo. Ctrl/Meta
                                    // combos (Ctrl+S) still bubble (spec 001).
                                    onkeydown: moonkale_ext_api::crash::event(move |e: dioxus::prelude::KeyboardEvent| {
                                        let primary = moonkale_ext_api::keys::primary(&e.modifiers());
                                        let field_undo = primary
                                            && matches!(e.key(), Key::Character(ref c)
                                                if c.eq_ignore_ascii_case("z") || c.eq_ignore_ascii_case("y"));
                                        if !primary || field_undo {
                                            e.stop_propagation();
                                        }
                                    }),
                                    CanvasHeader { id: format!("{id}-card-header"), scale: camera().scale,
                                        ondrag: moonkale_ext_api::crash::event({
                                            let bid = b.id.clone();
                                            move |event: CardDrag| {
                                                if broken.peek().is_some() { return; }
                                                let open = scope.peek().clone();
                                                if card_drag.peek().is_none() {
                                                    let original = flow.peek().scope(&open).and_then(|sc| sc.blocks.iter().find(|b| b.id == bid).map(|b| [b.x,b.y]));
                                                    if let Some(original) = original {
                                                        let before = flow.peek().to_json();
                                                        card_drag.set(Some((before, original)));
                                                    }
                                                }
                                                let start = card_drag.peek().clone();
                                                if let Some((before, original)) = start {
                                                    if event.cancelled {
                                                        if let Ok(old) = Flow::parse(&before) { flow.set(old); }
                                                    } else {
                                                        flow.with_mut(|f| { let _ = f.with_scope(&open, |blocks, _| {
                                                            if let Some(b) = blocks.iter_mut().find(|b| b.id == bid) {
                                                                let grid = if event.unsnapped { 0 } else { ws.settings.resolved.peek().editor.flow_grid };
                                                                let snap = |v: f64| if grid > 0 { (v / grid as f64).round() * grid as f64 } else { v };
                                                                b.x = snap(original[0] + event.delta[0] as f64);
                                                                b.y = snap(original[1] + event.delta[1] as f64);
                                                            }
                                                        }); });
                                                    }
                                                    if event.finished {
                                                        card_drag.set(None);
                                                        if !event.cancelled && before != flow.peek().to_json() { push_undo(undo_stack, redo_stack, before); }
                                                    }
                                                    sync(&flow, &mut last_text, &mut doc, &broken);
                                                }
                                            }
                                        }),
                                    div { class: "mk-flow-props-title",
                                        span { "{b.id}" }
                                        {
                                            let (r, m) = (b.id.clone(), b.id.clone());
                                            let (mut turn, mut flip) = (reorient, reorient);
                                            rsx! {
                                                button { onpointerdown: moonkale_ext_api::crash::event(move |e: dioxus::prelude::PointerEvent| e.stop_propagation()), class: "mk-btn mk-flow-rotate", title: t!(ws, L, "flow-rotate-title"),
                                                    onclick: moonkale_ext_api::crash::event(move |_| turn((vec![r.clone()], false))), {t!(ws, L, "flow-rotate")} }
                                                button { onpointerdown: moonkale_ext_api::crash::event(move |e: dioxus::prelude::PointerEvent| e.stop_propagation()), class: "mk-btn mk-flow-mirror", title: t!(ws, L, "flow-mirror-title"),
                                                    onclick: moonkale_ext_api::crash::event(move |_| flip((vec![m.clone()], true))), {t!(ws, L, "flow-mirror")} }
                                            }
                                        }
                                    }
                                    }
                                    for p in k.params.iter() {
                                        {
                                            let value = b.params.get(&p.name).cloned().unwrap_or_else(|| p.default.clone());
                                            let (bid, name) = (b.id.clone(), p.name.clone());
                                            let mut set_param = set_param;
                                            rsx! {
                                                label { key: "{p.name}", class: "mk-flow-param",
                                                    span { "{p.name}" }
                                                    match &p.kind {
                                                        ParamKind::Choice { options } => rsx! {
                                                            select { value: "{value}",
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| set_param((bid.clone(), name.clone(), e.value()))),
                                                                for o in options.iter() { option { value: "{o}", selected: *o == value, "{o}" } }
                                                            }
                                                        },
                                                        ParamKind::Bool => rsx! {
                                                            input { r#type: "checkbox", checked: value == "true",
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| set_param((bid.clone(), name.clone(), e.checked().to_string())) )}
                                                        },
                                                        // A space is one of the list or a typed
                                                        // dimension (`simplex(3)`, ADR-0032 §4).
                                                        ParamKind::Space { .. } => rsx! {
                                                            input { value: "{value}", size: 10, list: "{id}-spaces", class: "mk-flow-space",
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| set_param((bid.clone(), name.clone(), e.value())) )}
                                                        },
                                                        _ => rsx! {
                                                            input { value: "{value}", size: 6,
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| set_param((bid.clone(), name.clone(), e.value())) )}
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    datalist { id: "{id}-spaces",
                                        for sp in Space::CHOICES.iter() { option { value: "{sp}" } }
                                    }
                                    // The block's plate (ADR-0032 §1): one select puts it
                                    // in none, in a plate of this scope, or in a new
                                    // plate (nested in its current one); the plate's
                                    // index and size are edited below it.
                                    {
                                        let open = scope.read().clone();
                                        let plates: Vec<Plate> = flow.read().scope(&open).map(|sc| sc.plates.to_vec()).unwrap_or_default();
                                        let plate = b.plate.as_ref().and_then(|pid| plates.iter().find(|p| &p.id == pid).cloned());
                                        let current = b.plate.clone().unwrap_or_default();
                                        let who = vec![b.id.clone()];
                                        let (mut e0, mut e1, mut e2) = (edit_plates, edit_plates, edit_plates);
                                        rsx! {
                                            label { class: "mk-flow-param", title: t!(ws, L, "flow-plate-title"),
                                                span { {t!(ws, L, "flow-plate")} }
                                                select { class: "mk-flow-plate-pick", value: "{current}",
                                                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                                                        let v = e.value();
                                                        let op = match v.as_str() {
                                                            "" => PlateOp::Join(None),
                                                            NEW_PLATE => PlateOp::New,
                                                            _ => PlateOp::Join(Some(v)),
                                                        };
                                                        e0((op, who.clone()))
                                                    }),
                                                    option { value: "", selected: current.is_empty(), {t!(ws, L, "flow-plate-none")} }
                                                    for p in plates.iter() {
                                                        option { key: "{p.id}", value: "{p.id}", selected: p.id == current, "{p.label()}" }
                                                    }
                                                    option { value: NEW_PLATE, {t!(ws, L, "flow-plate-new")} }
                                                }
                                            }
                                            if let Some(p) = plate {
                                                {
                                                    let (pi, ps) = (p.id.clone(), p.id.clone());
                                                    rsx! {
                                                        label { class: "mk-flow-param", title: t!(ws, L, "flow-plate-index-title"),
                                                            span { {t!(ws, L, "flow-plate-index")} }
                                                            input { value: "{p.index}", size: 4, class: "mk-flow-plate-index",
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| e1((PlateOp::Index(pi.clone(), e.value()), Vec::new()))) }
                                                        }
                                                        label { class: "mk-flow-param", title: t!(ws, L, "flow-plate-size-title"),
                                                            span { {t!(ws, L, "flow-plate-size")} }
                                                            input { value: "{p.size}", size: 6, class: "mk-flow-plate-size", placeholder: "n",
                                                                onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| e2((PlateOp::Size(ps.clone(), e.value()), Vec::new()))) }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                }
                            }
                            }
                        }
                    }
                }
            }
        }
}

/// Bounds of the document-owned block centres in the open scope.
fn flow_scope_bounds(flow: &Flow, scope: &[String]) -> Option<[f64; 4]> {
    flow.scope(scope)?.blocks.iter().fold(None, |a, b| match a {
        None => Some([b.x, b.y, b.x, b.y]),
        Some([x0, y0, x1, y1]) => Some([x0.min(b.x), y0.min(b.y), x1.max(b.x), y1.max(b.y)]),
    })
}

/// The sidecar's declared world-space extent, shared by render and drag cleanup.
fn parameter_card_bounds(block: &Block, params: usize) -> [f32; 4] {
    [
        (block.x + 60.0) as f32,
        (block.y - 18.0) as f32,
        234.0,
        (42 + 26 * params) as f32,
    ]
}

/// Remember the pre-mutation copy on the undo stack (capped; a new action
/// empties the redo stack) — stage 7c's parity item.
fn push_undo(
    mut undo_stack: Signal<Vec<String>>,
    mut redo_stack: Signal<Vec<String>>,
    before: String,
) {
    undo_stack.with_mut(|u| {
        u.push(before);
        let len = u.len();
        if len > 100 {
            u.drain(..len - 100);
        }
    });
    redo_stack.write().clear();
}

/// Serialise the working copy into the document (dirty → Save). A broken
/// document is never written (#11): the panel may hold edits made before
/// the reload, and writing them would replace the file's text.
fn sync(
    flow: &Signal<Flow>,
    last_text: &mut Signal<String>,
    doc: &mut Signal<moonkale_ext_api::Document>,
    broken: &Signal<Option<String>>,
) {
    if broken.peek().is_some() {
        return;
    }
    let f = flow.read();
    let text = f.to_json();
    last_text.set(text.clone());
    doc.with_mut(|d| d.text = text);
}

/// Re-send the scene after a mutation (the engine matches by id). The
/// open scope's scene — the root's or the entered subflow's.
fn push_graph(
    eval: &Signal<Option<Eval>>,
    flow: &Signal<Flow>,
    scope: &[String],
    libs: &[FlowLibrary],
) {
    if let Some(ev) = eval.peek().as_ref() {
        let f = flow.read();
        let issues = validate(&f, libs);
        let scene = match f.scope(scope).and_then(|sc| {
            scope
                .last()
                .and_then(|id| f.subflow(id))
                .map(|sub| (sub, sc))
        }) {
            // An entered subflow: its own blocks and wires, plus its
            // declared boundary as pseudo-blocks (ADR-0021 §3).
            Some((sub, _)) => subflow_scene(&f, sub, libs, &issues),
            None => to_scene(&f, libs, &issues),
        };
        let _ = ev.send(ToJs::SetGraph { scene });
    }
}

/// One wire per input port (a new one replaces the old), only when the
/// types unify — and a pin wire, an equation the ModelingToolkit rung
/// needs (ADR-0020), connects in either drag order, may share its pin
/// with other wires (a bus), and never replaces anything. The renderer
/// never mutates the model. The wire lands in the open scope
/// (ADR-0021 §4): at the root, or inside the entered subflow — where a
/// boundary pseudo-block resolves through the declaration.
fn wire(
    flow: &mut Signal<Flow>,
    path: &[String],
    libs: &[FlowLibrary],
    from: &End,
    to: &End,
) -> (bool, String) {
    /// A wire is dataflow (leaves an output, enters an input) or an
    /// equation (both ends are pins) — the retention rule follows.
    enum Accepted {
        Dataflow,
        Equation,
    }
    // The type check reads; the write mutates — the two must not overlap.
    let checked = {
        let f = flow.read();
        let Some(sc) = f.scope(path) else {
            return (false, "wire: unknown scope".into());
        };
        let ports_of = |id: &str| -> Option<BlockPorts<'_>> {
            match path.last().and_then(|sid| f.subflow(sid)) {
                // Inside a subflow, `inner_ports` resolves a boundary
                // pseudo-block through the declaration (ADR-0021 §3)
                // and every other block as at the root.
                Some(sub) => inner_ports(&f, sub, libs, id),
                None => f.block(id).and_then(|b| f.ports_of(libs, b)),
            }
        };
        let (Some(fp), Some(tp)) = (ports_of(&from.node), (ports_of(&to.node))) else {
            return (false, "wire: unknown block kind".into());
        };
        let out = fp.outputs.iter().find(|p| p.name == from.port);
        let inp = tp.inputs.iter().find(|p| p.name == to.port);
        let pin_f = fp.connections.iter().find(|p| p.name == from.port);
        let pin_t = tp.connections.iter().find(|p| p.name == to.port);
        if let (Some(o), Some(i)) = (out, inp) {
            match o.ty.unify(&i.ty) {
                Some(_) => Ok(Accepted::Dataflow),
                None => Err(format!(
                    "{}.{} ({}) does not fit {}.{} ({})",
                    from.node,
                    from.port,
                    o.ty.describe(),
                    to.node,
                    to.port,
                    i.ty.describe()
                )),
            }
        } else if let (Some(a), Some(b)) = (pin_f, pin_t) {
            // The bipartite rule first (ADR-0022): two factors are refused
            // for being two factors, whatever their channels' types.
            if let Some(why) = bipartite_refusal(&fp, &tp) {
                return (false, why);
            }
            // Either drag order; domains unify symmetrically.
            match a.ty.unify(&b.ty).or_else(|| b.ty.unify(&a.ty)) {
                Some(_) => {
                    // The same pin on both ends is a short, and an equation
                    // already stored in either order is the same equation —
                    // store neither twice (the pins review's #3). Two
                    // different pins of one block are a real short circuit.
                    if from.node == to.node && from.port == to.port {
                        return (false, "a pin does not connect to itself".into());
                    }
                    let same = sc.wires.iter().any(|w| {
                        (w.from_block == from.node
                            && w.from_port == from.port
                            && w.to_block == to.node
                            && w.to_port == to.port)
                            || (w.from_block == to.node
                                && w.from_port == to.port
                                && w.to_block == from.node
                                && w.to_port == from.port)
                    });
                    if same {
                        return (false, "the same equation is already wired".into());
                    }
                    // A factor graph is bipartite, and a factor's
                    // channel holds one variable (ADR-0022) — the same
                    // words `validate` uses.
                    if let Some(why) = bipartite_refusal(&fp, &tp) {
                        return (false, why);
                    }
                    let degree = |node: &str, port: &str| {
                        sc.wires
                            .iter()
                            .filter(|w| {
                                (w.from_block == node && w.from_port == port)
                                    || (w.to_block == node && w.to_port == port)
                            })
                            .count()
                    };
                    for (ports, end) in [(&fp, from), (&tp, to)] {
                        if let Some(why) = channel_refusal(
                            ports,
                            &end.node,
                            &end.port,
                            degree(&end.node, &end.port),
                        ) {
                            return (false, why);
                        }
                    }
                    // Spaces, units and plates (ADR-0032) — again the
                    // words `validate` uses.
                    let candidate = Wire {
                        id: String::new(),
                        from_block: from.node.clone(),
                        from_port: from.port.clone(),
                        to_block: to.node.clone(),
                        to_port: to.port.clone(),
                        direction: None,
                    };
                    if let Some(why) = wire_refusal(&f, path, libs, &candidate) {
                        return (false, why);
                    }
                    Ok(Accepted::Equation)
                }
                None => Err(format!(
                    "{}.{} ({}) does not connect to {}.{} ({})",
                    from.node,
                    from.port,
                    a.ty.describe(),
                    to.node,
                    to.port,
                    b.ty.describe()
                )),
            }
        } else if out.is_some() || inp.is_some() || pin_f.is_some() || pin_t.is_some() {
            // The ports exist but cannot pair (an output against a pin).
            return (
                false,
                "an output connects to an input, a pin to a pin".into(),
            );
        } else {
            return (false, "wire: the port does not exist".into());
        }
    };
    match checked {
        Ok(kind) => {
            let mut taken = false;
            flow.with_mut(|f| {
                if f.with_scope(path, |_, wires| {
                    // One wire per input port — a dataflow rule. A pin is a
                    // bus: every wire to it is another `connect` argument.
                    if matches!(kind, Accepted::Dataflow) {
                        wires.retain(|w| !(w.to_block == to.node && w.to_port == to.port));
                    }
                    wires.push(Wire {
                        id: format!("w-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]),
                        from_block: from.node.clone(),
                        from_port: from.port.clone(),
                        to_block: to.node.clone(),
                        to_port: to.port.clone(),
                        direction: None,
                    });
                })
                .is_some()
                {
                    taken = true;
                }
            });
            (taken, String::new())
        }
        Err(why) => (false, why),
    }
}

/// How far right of a plate's members a joining block lands (a palette
/// column).
const PLATE_STEP: f64 = 165.0;

/// The plate select's value for "a new plate".
const NEW_PLATE: &str = "+new";

/// An edit of a scope's plates (ADR-0032 §1).
#[derive(Clone, Debug, PartialEq)]
enum PlateOp {
    /// The given blocks go into a new plate.
    New,
    /// The given blocks go into this plate, or into none.
    Join(Option<String>),
    /// A plate's index name.
    Index(String, String),
    /// A plate's size.
    Size(String, String),
}

/// Apply `op` to a scope's blocks and plates; `Err` says why it was
/// refused. A plate no block is in any more is removed.
fn apply_plate_op(
    op: &PlateOp,
    ids: &[String],
    blocks: &mut [Block],
    plates: &mut Vec<Plate>,
) -> Result<(), String> {
    match op {
        PlateOp::New => {
            let chosen: Vec<&Block> = blocks.iter().filter(|b| ids.contains(&b.id)).collect();
            let Some(first) = chosen.first() else {
                return Ok(());
            };
            let parent = first.plate.clone();
            if chosen.iter().any(|b| b.plate != parent) {
                return Err("the selected blocks are in different plates".into());
            }
            let id = (1..)
                .map(|n| format!("plate{n}"))
                .find(|id| !plates.iter().any(|p| &p.id == id))
                .unwrap_or_default();
            // An index not used by the plates around it.
            let around: Vec<String> = plates_of(
                plates,
                &Block {
                    plate: parent.clone(),
                    ..Default::default()
                },
            )
            .iter()
            .map(|p| p.index.clone())
            .collect();
            let index = ["i", "j", "k", "t", "l", "m"]
                .iter()
                .find(|x| !around.iter().any(|a| a == *x))
                .unwrap_or(&"n")
                .to_string();
            plates.push(Plate {
                id: id.clone(),
                index,
                size: String::new(),
                parent,
            });
            for b in blocks.iter_mut().filter(|b| ids.contains(&b.id)) {
                b.plate = Some(id.clone());
            }
        }
        PlateOp::Join(target) => {
            if let Some(t) = target {
                if !plates.iter().any(|p| &p.id == t) {
                    return Err(format!("there is no plate {t} here"));
                }
            }
            // The hull is the box around the plate's members (spec 031
            // §4), so a block joining from outside that box moves to its
            // right: otherwise the box would also cover the blocks in
            // between, which are not in the plate.
            let bbox = target.as_ref().and_then(|t| {
                blocks
                    .iter()
                    .filter(|b| !ids.contains(&b.id))
                    .filter(|b| plates_of(plates, b).iter().any(|p| &p.id == t))
                    .fold(None, |a: Option<[f64; 4]>, b| {
                        Some(match a {
                            None => [b.x, b.y, b.x, b.y],
                            Some([x0, y0, x1, y1]) => {
                                [x0.min(b.x), y0.min(b.y), x1.max(b.x), y1.max(b.y)]
                            }
                        })
                    })
            });
            let mut next_x = bbox.map(|[_, _, x1, _]| x1 + PLATE_STEP);
            for b in blocks.iter_mut().filter(|b| ids.contains(&b.id)) {
                b.plate = target.clone();
                if let (Some([x0, y0, x1, y1]), Some(x)) = (bbox, next_x) {
                    let inside = (x0..=x1).contains(&b.x) && (y0..=y1).contains(&b.y);
                    if !inside {
                        b.x = x;
                        b.y = y0;
                        next_x = Some(x + PLATE_STEP);
                    }
                }
            }
        }
        PlateOp::Index(pid, v) => {
            if let Some(p) = plates.iter_mut().find(|p| &p.id == pid) {
                p.index = v.trim().to_string();
            }
        }
        PlateOp::Size(pid, v) => {
            if let Some(p) = plates.iter_mut().find(|p| &p.id == pid) {
                p.size = v.trim().to_string();
            }
        }
    }
    // Plates nothing is in any more go (a plate around a used plate
    // stays).
    let used: std::collections::BTreeSet<String> = blocks
        .iter()
        .flat_map(|b| plates_of(plates, b).into_iter().map(|p| p.id.clone()))
        .collect();
    plates.retain(|p| used.contains(&p.id));
    Ok(())
}

/// The palette's next grid slot `(column, row)`: three columns, counting
/// from the number of blocks, skipping a slot a block already stands on
/// (a block moved there, or one that joined a plate).
fn free_slot(blocks: &[Block]) -> (f64, f64) {
    let taken = |col: f64, row: f64| {
        let (x, y) = (30.0 + col * 165.0, 30.0 + row * 170.0);
        blocks
            .iter()
            .any(|b| (b.x - x).abs() < 80.0 && (b.y - y).abs() < 80.0)
    };
    (blocks.len()..blocks.len() + 4096)
        .map(|n| ((n % 3) as f64, (n / 3) as f64))
        .find(|(c, r)| !taken(*c, *r))
        .unwrap_or(((blocks.len() % 3) as f64, (blocks.len() / 3) as f64))
}

fn snap_position(value: f64, grid: u16) -> f64 {
    if grid == 0 {
        value
    } else {
        (value / grid as f64).round() * grid as f64
    }
}

#[cfg(test)]
mod tests {

    fn b(id: &str, plate: Option<&str>) -> Block {
        Block {
            id: id.into(),
            plate: plate.map(String::from),
            ..Default::default()
        }
    }

    #[test]
    fn the_palette_skips_a_slot_a_block_stands_on() {
        let at = |id: &str, x: f64, y: f64| Block {
            id: id.into(),
            x,
            y,
            ..Default::default()
        };
        // Two blocks: the next slot is the third column…
        assert_eq!(
            free_slot(&[at("a", 30.0, 30.0), at("b", 195.0, 30.0)]),
            (2.0, 0.0)
        );
        // …unless a moved block stands there.
        assert_eq!(
            free_slot(&[at("a", 30.0, 30.0), at("b", 360.0, 30.0)]),
            (0.0, 1.0)
        );
    }

    #[test]
    fn plates_become_groups_outermost_first_with_their_badge() {
        let plates = vec![
            Plate {
                id: "inner".into(),
                index: "j".into(),
                size: "4".into(),
                parent: Some("outer".into()),
            },
            Plate {
                id: "outer".into(),
                index: "i".into(),
                ..Default::default()
            },
        ];
        let blocks = vec![b("a", Some("inner")), b("c", Some("outer")), b("d", None)];
        let g = plate_groups(&plates, &blocks);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].id, "plate:outer");
        assert_eq!(g[0].label, "i = 1…n");
        assert_eq!(g[0].members, vec!["a".to_string(), "c".to_string()]);
        assert_eq!(g[1].label, "j = 1…4");
        assert_eq!(g[1].members, vec!["a".to_string()]);
    }

    #[test]
    fn plate_ops_nest_refuse_mixed_plates_and_drop_empty_plates() {
        let mut blocks = vec![b("a", None), b("c", None), b("d", None)];
        let mut plates = Vec::new();
        let ids = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        apply_plate_op(&PlateOp::New, &ids(&["a", "c"]), &mut blocks, &mut plates).unwrap();
        assert_eq!(plates.len(), 1);
        assert_eq!(plates[0].index, "i");
        assert_eq!(blocks[0].plate.as_deref(), Some("plate1"));
        // Nested: a new plate inside the shared one takes the next index.
        apply_plate_op(&PlateOp::New, &ids(&["a"]), &mut blocks, &mut plates).unwrap();
        assert_eq!(plates[1].parent.as_deref(), Some("plate1"));
        assert_eq!(plates[1].index, "j");
        // Mixed plates are refused, nothing changes.
        let before = (blocks.clone(), plates.clone());
        let err = apply_plate_op(&PlateOp::New, &ids(&["a", "d"]), &mut blocks, &mut plates);
        assert!(err.is_err());
        assert_eq!((blocks.clone(), plates.clone()), before);
        apply_plate_op(
            &PlateOp::Size("plate1".into(), " 3 ".into()),
            &[],
            &mut blocks,
            &mut plates,
        )
        .unwrap();
        assert_eq!(plates[0].size, "3");
        // Back to the outer plate: the inner one is empty and goes.
        apply_plate_op(
            &PlateOp::Join(Some("plate1".into())),
            &ids(&["a"]),
            &mut blocks,
            &mut plates,
        )
        .unwrap();
        assert_eq!(blocks[0].plate.as_deref(), Some("plate1"));
        assert_eq!(plates.len(), 1);
        apply_plate_op(
            &PlateOp::Join(None),
            &ids(&["a", "c"]),
            &mut blocks,
            &mut plates,
        )
        .unwrap();
        assert!(plates.is_empty() && blocks.iter().all(|b| b.plate.is_none()));
        // Join another block into an existing plate.
        apply_plate_op(&PlateOp::New, &ids(&["a"]), &mut blocks, &mut plates).unwrap();
        let pid = plates[0].id.clone();
        blocks[1].x = 500.0; // c stands away from the plate
        apply_plate_op(
            &PlateOp::Join(Some(pid.clone())),
            &ids(&["c"]),
            &mut blocks,
            &mut plates,
        )
        .unwrap();
        assert_eq!(blocks[1].plate.as_deref(), Some(pid.as_str()));
        // c joined from outside the plate's box: it moved next to a.
        assert_eq!(
            (blocks[1].x, blocks[1].y),
            (blocks[0].x + PLATE_STEP, blocks[0].y)
        );
        assert!(apply_plate_op(
            &PlateOp::Join(Some("nope".into())),
            &ids(&["d"]),
            &mut blocks,
            &mut plates
        )
        .is_err());
        apply_plate_op(
            &PlateOp::Join(None),
            &ids(&["a", "c"]),
            &mut blocks,
            &mut plates,
        )
        .unwrap();
        assert!(plates.is_empty());
    }

    use super::*;
    use moonkale_ext_api::flow::Subflow;
    use moonkale_ext_api::flow::{Anchor, Side, Symbol};

    /// A `.flow.json` whose wire names a deleted block parses — `validate`
    /// reports it — and must not panic the scene build (the review's #2).
    #[test]
    fn to_scene_skips_a_wire_whose_block_is_gone() {
        let flow = Flow::parse(
            r#"{"version":1,"blocks":[
                {"id":"a","kind":"lux/Input","x":0,"y":0,"params":{}},
                {"id":"b","kind":"lux/Dense","x":10,"y":10,"params":{}}],
            "wires":[{"id":"w1","from_block":"a","from_port":"out",
                      "to_block":"ghost","to_port":"in"}]}"#,
        )
        .expect("parses");
        let scene = to_scene(&flow, &[], &[]);
        assert_eq!(scene.nodes.len(), 2);
        assert!(
            scene.edges.is_empty(),
            "the dangling wire draws nothing instead of panicking"
        );

        // The wire to an existing block still draws.
        let flow = Flow::parse(
            r#"{"version":1,"blocks":[
                {"id":"a","kind":"lux/Input","x":0,"y":0,"params":{}},
                {"id":"b","kind":"lux/Dense","x":10,"y":10,"params":{}}],
            "wires":[{"id":"w1","from_block":"a","from_port":"out",
                      "to_block":"b","to_port":"in"}]}"#,
        )
        .expect("parses");
        let scene = to_scene(&flow, &[], &[]);
        assert_eq!(scene.edges.len(), 1);
        assert_eq!(scene.edges[0].a, 0);
        assert_eq!(scene.edges[0].b, 1);
    }

    // ---- ADR-0020: undirected pins -------------------------------------

    use moonkale_ext_api::flow::{BlockKind, FlowLibrary, Port, PortType};

    /// A mixed library: two acausal components (electrical pins) and one
    /// directed pair, so both wire rules are exercised against the panel.
    fn pin_lib() -> FlowLibrary {
        let pin = |n: &str| Port {
            name: n.into(),
            ty: PortType::Named {
                name: "electrical".into(),
            },
            required: false,
        };
        let port = |n: &str, ty: PortType, required: bool| Port {
            name: n.into(),
            ty,
            required,
        };
        FlowLibrary {
            id: "m",
            name: "MTK",
            language: "none",
            codegen: None,
            blocks: vec![
                BlockKind {
                    id: "resistor".into(),
                    name: "Resistor".into(),
                    category: "electrical".into(),
                    description: String::new(),
                    inputs: vec![],
                    outputs: vec![],
                    connections: vec![pin("p"), pin("n")],
                    params: vec![],
                    role: None,
                    symbol: None,
                    caption: None,
                    directed: false,
                },
                BlockKind {
                    id: "ground".into(),
                    name: "Ground".into(),
                    category: "electrical".into(),
                    description: String::new(),
                    inputs: vec![],
                    outputs: vec![],
                    connections: vec![pin("g")],
                    params: vec![],
                    role: None,
                    symbol: None,
                    caption: None,
                    directed: false,
                },
                BlockKind {
                    id: "src".into(),
                    name: "Source".into(),
                    category: "io".into(),
                    description: String::new(),
                    inputs: vec![],
                    outputs: vec![port("out", PortType::Scalar, false)],
                    connections: vec![],
                    params: vec![],
                    role: None,
                    symbol: None,
                    caption: None,
                    directed: false,
                },
                BlockKind {
                    id: "mass".into(),
                    name: "Mass".into(),
                    category: "mechanical".into(),
                    description: String::new(),
                    inputs: vec![],
                    outputs: vec![],
                    connections: vec![Port {
                        name: "flange".into(),
                        ty: PortType::Named {
                            name: "mechanical".into(),
                        },
                        required: false,
                    }],
                    params: vec![],
                    role: None,
                    symbol: None,
                    caption: None,
                    directed: false,
                },
                BlockKind {
                    id: "sink".into(),
                    name: "Sink".into(),
                    category: "io".into(),
                    description: String::new(),
                    inputs: vec![port("in", PortType::Scalar, false)],
                    outputs: vec![],
                    connections: vec![],
                    params: vec![],
                    role: None,
                    symbol: None,
                    caption: None,
                    directed: false,
                },
            ],
        }
    }

    /// A block referencing a subflow, for the scope tests.
    fn sub_block(id: &str, sub: &str) -> Block {
        Block {
            id: id.into(),
            kind: "subflow".into(),
            subflow: Some(sub.into()),
            ..Default::default()
        }
    }

    fn end(node: &str, port: &str) -> End {
        End {
            node: node.into(),
            port: port.into(),
        }
    }

    #[test]
    fn subflow_scene_draws_the_boundary_as_pseudo_blocks() {
        let libs = vec![pin_lib()];
        let mut f = Flow::new();
        let mut amp = sub_amp();
        // Inside: a resistor fed by the boundary input x, joined at the
        // boundary pin p.
        amp.blocks = vec![Block {
            id: "r".into(),
            kind: "m/resistor".into(),
            ..Default::default()
        }];
        amp.wires = vec![
            Wire {
                id: "w1".into(),
                from_block: "boundary/x".into(),
                from_port: "x".into(),
                to_block: "r".into(),
                to_port: "p".into(),
                direction: None,
            },
            Wire {
                id: "w2".into(),
                from_block: "boundary/p".into(),
                from_port: "p".into(),
                to_block: "r".into(),
                to_port: "n".into(),
                direction: None,
            },
        ];
        f.subflows = vec![amp];
        let sub = f.subflow("amp").unwrap();
        let scene = subflow_scene(&f, sub, &libs, &[]);
        // The declared boundary rides the edges: x on the left, y on the
        // right, p on the top (ADR-0021 §3).
        let by_id = |id: &str| scene.nodes.iter().find(|n| n.id == id);
        assert_eq!(by_id("boundary/x").unwrap().kind, "boundary/in");
        assert_eq!(by_id("boundary/y").unwrap().kind, "boundary/out");
        assert_eq!(by_id("boundary/p").unwrap().kind, "boundary/pin");
        assert!(scene.nodes.iter().any(|n| n.id == "r"));
        // w2 is an equation through the boundary pin — no arrow.
        assert!(!scene.edges.iter().find(|e| e.id == "w2").unwrap().directed);
        // The boundary pseudo-blocks carry their declared port: x is an
        // output inside (a source), y an input, p a pin.
        let x_out = scene
            .ports
            .iter()
            .any(|p| p.name == "x" && p.direction == "out");
        let y_in = scene
            .ports
            .iter()
            .any(|p| p.name == "y" && p.direction == "in");
        let p_pin = scene
            .ports
            .iter()
            .any(|p| p.name == "p" && p.direction == "both");
        assert!(x_out && y_in && p_pin, "the boundary's sides flip inside");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn wires_land_in_the_open_scope_and_through_its_boundary() {
        #[component]
        fn Host() -> Element {
            rsx! {}
        }
        let mut dom = VirtualDom::new(Host);
        dom.rebuild_in_place();
        let libs = vec![pin_lib()];
        let mut flow = dom.in_scope(ScopeId::ROOT, || {
            Signal::new_in_scope(Flow::new(), ScopeId::ROOT)
        });
        flow.with_mut(|f| {
            let mut amp = sub_amp();
            amp.blocks = vec![
                Block {
                    id: "r".into(),
                    kind: "m/resistor".into(),
                    ..Default::default()
                },
                Block {
                    id: "k".into(),
                    kind: "m/sink".into(),
                    ..Default::default()
                },
            ];
            f.subflows = vec![amp];
            f.blocks = vec![sub_block("sub_1", "amp")];
        });
        let path = vec!["amp".to_string()];
        // A dataflow wire from the boundary input x (a source inside)
        // into the sink.
        let (ok, _) = wire(
            &mut flow,
            &path,
            &libs,
            &end("boundary/x", "x"),
            &end("k", "in"),
        );
        assert!(ok, "the boundary input feeds the inside");
        // The boundary pin joins the inside — an equation, either order.
        let (ok, _) = wire(
            &mut flow,
            &path,
            &libs,
            &end("boundary/p", "p"),
            &end("r", "n"),
        );
        assert!(ok, "the boundary pin joins the inside");
        // The wires landed in the subflow, not the root.
        assert_eq!(flow.read().subflow("amp").unwrap().wires.len(), 2);
        assert!(flow.read().wires.is_empty());
        // A mechanical flange onto the boundary pin: refused inside too.
        flow.with_mut(|f| {
            f.subflows
                .iter_mut()
                .find(|s| s.id == "amp")
                .unwrap()
                .blocks
                .push(Block {
                    id: "mm".into(),
                    kind: "m/mass".into(),
                    ..Default::default()
                });
        });
        let (ok, why) = wire(
            &mut flow,
            &path,
            &libs,
            &end("mm", "flange"),
            &end("boundary/p", "p"),
        );
        assert!(!ok, "the domain rule holds through the boundary");
        assert!(why.contains("does not connect"), "{why}");
    }

    /// `wire` lives on signals; a parked VirtualDom gives the test a
    /// runtime scope for them (the desktop smoke check's trick, in-process).
    #[tokio::test(flavor = "current_thread")]
    async fn pin_wires_accept_both_orders_buses_and_keep_replacement_rules() {
        #[component]
        fn Host() -> Element {
            rsx! {}
        }
        let mut dom = VirtualDom::new(Host);
        dom.rebuild_in_place();
        let libs = vec![pin_lib()];
        let mut flow = dom.in_scope(ScopeId::ROOT, || {
            Signal::new_in_scope(Flow::new(), ScopeId::ROOT)
        });
        flow.with_mut(|f| {
            f.blocks = vec![
                Block {
                    id: "r".into(),
                    kind: "m/resistor".into(),
                    ..Default::default()
                },
                Block {
                    id: "g".into(),
                    kind: "m/ground".into(),
                    ..Default::default()
                },
                Block {
                    id: "r2".into(),
                    kind: "m/resistor".into(),
                    ..Default::default()
                },
                Block {
                    id: "s".into(),
                    kind: "m/src".into(),
                    ..Default::default()
                },
                Block {
                    id: "k".into(),
                    kind: "m/sink".into(),
                    ..Default::default()
                },
            ];
        });

        // Either drag order connects (an equation has no direction).
        let (ok, _) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("g", "g"));
        assert!(ok, "pin → pin connects");
        let (ok, _) = wire(&mut flow, &[], &libs, &end("g", "g"), &end("r2", "n"));
        assert!(ok, "the same pin accepts the other drag order");

        // A pin is a bus: the ground's one pin now carries two wires, both kept.
        assert_eq!(flow.read().wires.len(), 2);
        assert_eq!(
            flow.read()
                .wires
                .iter()
                .filter(|w| w.from_port == "g" || w.to_port == "g")
                .count(),
            2,
            "a pin may carry several wires"
        );

        // The same equation twice — either drag order — and a pin onto
        // itself: stored neither (the pins review's #3).
        let (ok, _) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("g", "g"));
        assert!(!ok, "the same equation is not stored twice");
        let (ok, _) = wire(&mut flow, &[], &libs, &end("g", "g"), &end("r", "p"));
        assert!(!ok, "nor in the other order");
        let (ok, _) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("r", "p"));
        assert!(!ok, "a pin does not connect to itself");
        // Two different pins of one block: a short circuit, allowed.
        let (ok, _) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("r", "n"));
        assert!(ok, "two pins of the same block make a short circuit");
        assert_eq!(
            flow.read().wires.len(),
            3,
            "the duplicate wires were refused"
        );

        // Directed wires keep their one-wire-per-input replacement.
        wire(&mut flow, &[], &libs, &end("s", "out"), &end("k", "in"));
        let (ok, _) = wire(&mut flow, &[], &libs, &end("s", "out"), &end("k", "in"));
        assert!(ok);
        assert_eq!(
            flow.read()
                .wires
                .iter()
                .filter(|w| w.to_port == "in")
                .count(),
            1,
            "a new input wire replaces the old one"
        );

        // A directed port onto a pin is a mixed wire — the ports exist,
        // they just do not pair (the pins review's #5).
        let (ok, why) = wire(&mut flow, &[], &libs, &end("s", "out"), &end("r", "p"));
        assert!(!ok, "an output does not connect to a pin");
        assert!(why.contains("a pin to a pin"), "{why}");
    }

    #[test]
    fn to_scene_points_a_directed_wire_the_way_messages_travel() {
        use moonkale_ext_api::flow::Direction;
        let kind = |id: &str, pin: &str, role: Role| BlockKind {
            id: id.into(),
            name: id.into(),
            connections: vec![Port {
                name: pin.into(),
                ty: PortType::Any,
                required: false,
            }],
            role: Some(role),
            directed: role == Role::Factor,
            ..Default::default()
        };
        let libs = vec![FlowLibrary {
            id: "d",
            name: "Directed",
            language: "none",
            codegen: None,
            blocks: vec![
                kind("variable", "x", Role::Variable),
                kind("factor", "y", Role::Factor),
            ],
        }];
        let mut f = Flow::new();
        for (id, k) in [("v", "variable"), ("f", "factor")] {
            f.blocks.push(Block {
                id: id.into(),
                kind: format!("d/{k}"),
                ..Default::default()
            });
        }
        // Dragged from the variable to the factor.
        f.wires = vec![Wire {
            id: "w".into(),
            from_block: "v".into(),
            from_port: "x".into(),
            to_block: "f".into(),
            to_port: "y".into(),
            direction: None,
        }];
        let ends = |f: &Flow| {
            let scene = to_scene(f, &libs, &[]);
            let e = &scene.edges[0];
            (e.directed, e.a, e.a_port.to_string(), e.b)
        };
        // Both ways: an equation, no arrowhead.
        assert!(!ends(&f).0);
        // Emitting: the head (at `b`) is on the variable, block 0.
        f.wires[0].direction = Some(Direction::Emitting);
        assert_eq!(ends(&f), (true, 1, "y".into(), 0));
        // Absorbing: the head is on the factor, block 1.
        f.wires[0].direction = Some(Direction::Absorbing);
        assert_eq!(ends(&f), (true, 0, "x".into(), 1));
    }

    #[test]
    fn to_scene_draws_pins_on_the_sides_and_equations_without_arrows() {
        let libs = vec![pin_lib()];
        let mut f = Flow::new();
        f.blocks = vec![
            Block {
                id: "r".into(),
                kind: "m/resistor".into(),
                ..Default::default()
            },
            Block {
                id: "g".into(),
                kind: "m/ground".into(),
                ..Default::default()
            },
            Block {
                id: "s".into(),
                kind: "m/src".into(),
                ..Default::default()
            },
            Block {
                id: "k".into(),
                kind: "m/sink".into(),
                ..Default::default()
            },
        ];
        f.wires = vec![
            Wire {
                id: "w1".into(),
                from_block: "r".into(),
                from_port: "p".into(),
                to_block: "g".into(),
                to_port: "g".into(),
                direction: None,
            },
            Wire {
                id: "w2".into(),
                from_block: "s".into(),
                from_port: "out".into(),
                to_block: "k".into(),
                to_port: "in".into(),
                direction: None,
            },
        ];
        let scene = to_scene(&f, &libs, &[]);
        // The equation carries no arrow; the dataflow wire does.
        assert!(!scene.edges.iter().find(|e| e.id == "w1").unwrap().directed);
        assert!(scene.edges.iter().find(|e| e.id == "w2").unwrap().directed);
        // A two-pin part lies in its line — p left, n right — and a lone
        // pin takes the left (ADR-0024); none rides the top. Drawn `both`.
        let pins: Vec<&OutPort> = scene
            .ports
            .iter()
            .filter(|p| p.direction == "both")
            .collect();
        assert_eq!(pins.len(), 3, "2 + 1 + 0 + 0 resistor/ground pins");
        let side = |node: usize, name: &str| {
            pins.iter()
                .find(|p| p.node == node && p.name == name)
                .unwrap()
                .side
        };
        assert_eq!(side(0, "p"), "left");
        assert_eq!(side(0, "n"), "right");
        assert_eq!(side(1, "g"), "left");
        assert!(
            scene.nodes.iter().all(|n| n.symbol.is_none()),
            "no kind draws a symbol"
        );
    }

    #[test]
    fn a_turn_maps_each_side_clockwise_and_a_mirror_swaps_left_and_right() {
        // A point at offset t on each side, turned a quarter clockwise.
        assert_eq!(turned("top", 0.2, 1, false), ("right", 0.2));
        assert_eq!(turned("right", 0.2, 1, false), ("bottom", 0.8));
        assert_eq!(turned("bottom", 0.2, 1, false), ("left", 0.2));
        assert_eq!(turned("left", 0.2, 1, false), ("top", 0.8));
        // Four turns are none; two put left on the right, reversed.
        assert_eq!(turned("left", 0.3, 4, false), ("left", 0.3));
        let (side, offset) = turned("left", 0.25, 2, false);
        assert_eq!(side, "right");
        assert!((offset - 0.75).abs() < 1e-6);
        // The mirror comes first, in the block's own frame.
        assert_eq!(turned("left", 0.25, 0, true), ("right", 0.25));
        assert_eq!(turned("top", 0.25, 0, true), ("top", 0.75));
        assert_eq!(turned("left", 0.5, 1, true), ("bottom", 0.5));
    }

    #[test]
    fn a_turned_block_swaps_its_box_and_turns_its_pins() {
        let mut lib = pin_lib();
        let r = lib.blocks.iter_mut().find(|k| k.id == "resistor").unwrap();
        r.symbol = Some(Symbol {
            width: 80.0,
            height: 32.0,
            path: "M 0 16 H 80".into(),
            anchors: vec![
                Anchor {
                    port: "p".into(),
                    side: Side::Left,
                    offset: 0.5,
                },
                Anchor {
                    port: "n".into(),
                    side: Side::Right,
                    offset: 0.5,
                },
            ],
        });
        let libs = vec![lib];
        let mut f = Flow::new();
        f.blocks = vec![Block {
            id: "r".into(),
            kind: "m/resistor".into(),
            turn: 1,
            ..Default::default()
        }];
        let scene = to_scene(&f, &libs, &[]);
        let n = &scene.nodes[0];
        assert_eq!(
            (n.width, n.height, n.turn),
            (16.0, 40.0, 1),
            "standing upright"
        );
        let side = |name: &str| scene.ports.iter().find(|p| p.name == name).unwrap().side;
        assert_eq!((side("p"), side("n")), ("top", "bottom"));
        // Mirrored left to right as seen, an upright part keeps its ends
        // (the drawing flips across its own axis).
        f.blocks[0].flip();
        let scene = to_scene(&f, &libs, &[]);
        let side = |name: &str| scene.ports.iter().find(|p| p.name == name).unwrap().side;
        assert_eq!((side("p"), side("n")), ("top", "bottom"));
        assert_eq!((scene.nodes[0].turn, scene.nodes[0].mirror), (3, true));
        // Turned on to lie down again, mirrored: p on the right.
        f.blocks[0].rotate();
        let scene = to_scene(&f, &libs, &[]);
        let side = |name: &str| scene.ports.iter().find(|p| p.name == name).unwrap().side;
        assert_eq!((side("p"), side("n")), ("right", "left"));
    }

    #[test]
    fn a_caption_fills_its_holes_from_wires_then_params_then_defaults() {
        let mut lib = rx_lib();
        let k = lib.blocks.iter_mut().find(|k| k.id == "normal").unwrap();
        k.caption = Some("{out} ~ N({mean}, {variance}) {s}".into());
        k.params = vec![moonkale_ext_api::flow::Param {
            name: "variance".into(),
            kind: ParamKind::Float,
            default: "1.0".into(),
        }];
        let libs = vec![lib];
        let mut f = Flow::new();
        f.blocks = vec![
            Block {
                id: "f".into(),
                kind: "rx/normal".into(),
                params: [("s".to_string(), "2".to_string())].into(),
                ..Default::default()
            },
            Block {
                id: "t".into(),
                kind: "rx/variable".into(),
                params: [("name".to_string(), "θ".to_string())].into(),
                ..Default::default()
            },
        ];
        let caption = |f: &Flow| {
            to_scene(f, &libs, &[])
                .nodes
                .iter()
                .find(|n| n.id == "f")
                .unwrap()
                .caption
                .clone()
        };
        // Unwired: a hole naming nothing is `?`, a parameter its value or
        // its default.
        assert_eq!(caption(&f).as_deref(), Some("? ~ N(?, 1.0) 2"));
        // A wired port names the block at the other end.
        f.wires = vec![Wire {
            id: "w".into(),
            from_block: "t".into(),
            from_port: "x".into(),
            to_block: "f".into(),
            to_port: "out".into(),
            direction: None,
        }];
        assert_eq!(caption(&f).as_deref(), Some("θ ~ N(?, 1.0) 2"));
        let scene = to_scene(&f, &libs, &[]);
        let t = scene.nodes.iter().find(|n| n.id == "t").unwrap();
        assert!(t.caption.is_none(), "a kind without a template has none");
    }

    #[test]
    fn a_symbol_sizes_the_block_draws_it_and_anchors_its_pins() {
        let mut lib = pin_lib();
        let k = lib.blocks.iter_mut().find(|k| k.id == "ground").unwrap();
        k.symbol = Some(Symbol {
            width: 30.0,
            height: 24.0,
            path: "M 15 0 V 10 M 3 10 H 27".into(),
            anchors: vec![Anchor {
                port: "g".into(),
                side: Side::Top,
                offset: 0.5,
            }],
        });
        let r = lib.blocks.iter_mut().find(|k| k.id == "resistor").unwrap();
        // Anchors only one pin: the other keeps its default side.
        r.symbol = Some(Symbol {
            width: 60.0,
            height: 20.0,
            path: "M 0 10 H 60".into(),
            anchors: vec![Anchor {
                port: "p".into(),
                side: Side::Bottom,
                offset: 0.25,
            }],
        });
        let libs = vec![lib];
        let mut f = Flow::new();
        f.blocks = vec![
            Block {
                id: "g".into(),
                kind: "m/ground".into(),
                ..Default::default()
            },
            Block {
                id: "r".into(),
                kind: "m/resistor".into(),
                ..Default::default()
            },
        ];
        let scene = to_scene(&f, &libs, &[]);
        let g = &scene.nodes[0];
        assert_eq!(g.symbol, Some("M 15 0 V 10 M 3 10 H 27"));
        assert_eq!(
            (g.shape, g.width, g.height),
            ("rect", 15.0, 12.0),
            "half-extents"
        );
        let port = |node: usize, name: &str| {
            scene
                .ports
                .iter()
                .find(|p| p.node == node && p.name == name)
                .unwrap()
        };
        assert_eq!(port(0, "g").side, "top");
        assert_eq!(port(1, "p").side, "bottom");
        assert_eq!(port(1, "p").offset, 0.25);
        assert_eq!(port(1, "n").side, "right", "unanchored: the default rule");
        assert_eq!(port(1, "n").offset, 0.5);
    }

    // ---- ADR-0021: subflows ---------------------------------------------

    /// A subflow with a declared boundary: one input, one output and an
    /// electrical pin.
    fn sub_amp() -> Subflow {
        let port = |n: &str, ty: PortType, required: bool| Port {
            name: n.into(),
            ty,
            required,
        };
        Subflow {
            id: "amp".into(),
            name: "Amplifier".into(),
            inputs: vec![port("x", PortType::Any, false)],
            outputs: vec![port("y", PortType::Any, false)],
            connections: vec![port(
                "p",
                PortType::Named {
                    name: "electrical".into(),
                },
                false,
            )],
            ..Default::default()
        }
    }

    #[test]
    fn to_scene_draws_a_subflow_block_with_its_declared_boundary() {
        let libs = vec![pin_lib()];
        let mut f = Flow::new();
        f.subflows = vec![sub_amp()];
        f.blocks = vec![
            Block {
                id: "sub_1".into(),
                kind: "subflow".into(),
                subflow: Some("amp".into()),
                ..Default::default()
            },
            Block {
                id: "r".into(),
                kind: "m/resistor".into(),
                ..Default::default()
            },
        ];
        // An equation onto the subsystem's declared pin, drawn like any
        // pin wire — without an arrow, from the block's left edge.
        f.wires = vec![Wire {
            id: "w1".into(),
            from_block: "sub_1".into(),
            from_port: "p".into(),
            to_block: "r".into(),
            to_port: "p".into(),
            direction: None,
        }];
        let scene = to_scene(&f, &libs, &[]);
        let node = scene.nodes.iter().find(|n| n.id == "sub_1").unwrap();
        assert_eq!(
            node.label, "Amplifier",
            "the block shows the subflow's name"
        );
        assert_eq!(node.kind, "subflow");
        assert_eq!(node.color, "#b48cf0");
        assert!(
            !scene.edges[0].directed,
            "a boundary pin wire is an equation"
        );
        // The declared boundary is the parent block's ports: the input on
        // the left, the output on the right, the lone pin on the left too.
        let port = |name: &str| scene.ports.iter().find(|p| p.name == name && p.node == 0);
        assert_eq!(port("x").unwrap().side, "left");
        assert_eq!(port("x").unwrap().direction, "in");
        assert_eq!(port("y").unwrap().side, "right");
        assert_eq!(port("y").unwrap().direction, "out");
        assert_eq!(port("p").unwrap().side, "left");
        assert_eq!(port("p").unwrap().direction, "both");
    }

    /// `wire` lives on signals; a parked VirtualDom gives the test a
    /// runtime scope for them.
    #[tokio::test(flavor = "current_thread")]
    async fn wires_reach_a_subflow_block_through_its_boundary() {
        #[component]
        fn Host() -> Element {
            rsx! {}
        }
        let mut dom = VirtualDom::new(Host);
        dom.rebuild_in_place();
        let libs = vec![pin_lib()];
        let mut flow = dom.in_scope(ScopeId::ROOT, || {
            Signal::new_in_scope(Flow::new(), ScopeId::ROOT)
        });
        flow.with_mut(|f| {
            f.subflows = vec![sub_amp()];
            f.blocks = vec![
                Block {
                    id: "sub_1".into(),
                    kind: "subflow".into(),
                    subflow: Some("amp".into()),
                    ..Default::default()
                },
                Block {
                    id: "r".into(),
                    kind: "m/resistor".into(),
                    ..Default::default()
                },
            ];
        });
        // The declared pin is a pin: an equation, either drag order.
        let (ok, _) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("sub_1", "p"));
        assert!(ok, "a resistor's pin connects to the boundary pin");
        // The declared input is an input: one wire per input port, the
        // boundary included (a second source replaces the first).
        flow.with_mut(|f| {
            f.blocks.push(Block {
                id: "s".into(),
                kind: "m/src".into(),
                ..Default::default()
            });
            f.blocks.push(Block {
                id: "s2".into(),
                kind: "m/src".into(),
                ..Default::default()
            });
        });
        let (ok, _) = wire(&mut flow, &[], &libs, &end("s", "out"), &end("sub_1", "x"));
        assert!(ok, "the declared input takes a dataflow wire");
        let (ok, _) = wire(&mut flow, &[], &libs, &end("s2", "out"), &end("sub_1", "x"));
        assert!(ok);
        assert_eq!(
            flow.read()
                .wires
                .iter()
                .filter(|w| w.to_port == "x")
                .count(),
            1,
            "one wire per input, the boundary included"
        );
        // A missing subflow is refused, not panicked on.
        flow.with_mut(|f| f.subflows.clear());
        let (ok, why) = wire(&mut flow, &[], &libs, &end("r", "p"), &end("sub_1", "p"));
        assert!(!ok, "a block whose subflow is gone takes no wire");
        assert!(why.contains("unknown block kind"), "{why}");
    }

    /// A factor-graph library (ADR-0022): a variable, a factor with two
    /// channels.
    fn rx_lib() -> FlowLibrary {
        let pin = |n: &str| Port {
            name: n.into(),
            ty: PortType::Any,
            required: false,
        };
        FlowLibrary {
            id: "rx",
            name: "RxInfer",
            language: "none",
            codegen: None,
            blocks: vec![
                BlockKind {
                    id: "variable".into(),
                    name: "x".into(),
                    connections: vec![pin("x")],
                    role: Some(Role::Variable),
                    ..Default::default()
                },
                BlockKind {
                    id: "normal".into(),
                    name: "Normal".into(),
                    connections: vec![pin("out"), pin("mean")],
                    role: Some(Role::Factor),
                    ..Default::default()
                },
            ],
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn the_wire_gesture_keeps_a_factor_graph_bipartite() {
        #[component]
        fn Host() -> Element {
            rsx! {}
        }
        let mut dom = VirtualDom::new(Host);
        dom.rebuild_in_place();
        let libs = vec![rx_lib()];
        let mut flow = dom.in_scope(ScopeId::ROOT, || {
            Signal::new_in_scope(Flow::new(), ScopeId::ROOT)
        });
        flow.with_mut(|f| {
            for (id, kind) in [
                ("x", "variable"),
                ("y", "variable"),
                ("f", "normal"),
                ("g", "normal"),
            ] {
                f.blocks.push(Block {
                    id: id.into(),
                    kind: format!("rx/{kind}"),
                    ..Default::default()
                });
            }
        });
        let (ok, why) = wire(&mut flow, &[], &libs, &end("f", "out"), &end("g", "mean"));
        assert!(!ok, "factor – factor is refused");
        assert!(why.contains("factors connect to variables"), "{why}");
        let (ok, why) = wire(&mut flow, &[], &libs, &end("x", "x"), &end("y", "x"));
        assert!(!ok, "variable – variable is refused");
        assert!(why.contains("variables connect to factors"), "{why}");
        // Variable – factor, either drag order; a variable fans out.
        assert!(wire(&mut flow, &[], &libs, &end("f", "out"), &end("x", "x")).0);
        assert!(wire(&mut flow, &[], &libs, &end("x", "x"), &end("g", "mean")).0);
        // A channel holds one variable: f.out already has x.
        let (ok, why) = wire(&mut flow, &[], &libs, &end("y", "x"), &end("f", "out"));
        assert!(!ok, "a second variable on one channel is refused");
        assert!(why.contains("not a bus"), "{why}");
        assert_eq!(flow.read().wires.len(), 2);
        assert_eq!(validate(&flow.read(), &libs), vec![]);
        // Variables draw as circles, factors as blocks.
        flow.with_mut(|f| {
            f.blocks[0].params.insert("name".into(), "θ".into());
        });
        let f = flow.read();
        let scene = to_scene(&f, &libs, &[]);
        let shape = |id: &str| scene.nodes.iter().find(|n| n.id == id).unwrap().shape;
        assert_eq!(shape("x"), "circle");
        // A variable is labelled with its name once it has one.
        assert_eq!(scene.nodes.iter().find(|n| n.id == "x").unwrap().label, "θ");
        assert_eq!(
            scene.nodes.iter().find(|n| n.id == "f").unwrap().label,
            "Normal"
        );
        assert_eq!(shape("f"), "rect");
    }

    #[test]
    fn the_palette_opens_on_the_library_the_document_uses() {
        let libs = vec![pin_lib(), rx_lib()];
        let mut f = Flow::new();
        assert_eq!(document_library(&f, &libs), None, "an empty flow has none");
        f.blocks.push(Block {
            id: "x".into(),
            kind: "rx/variable".into(),
            ..Default::default()
        });
        assert_eq!(document_library(&f, &libs), Some(1));
        // A subflow block has no library; its inside decides.
        f.blocks = vec![Block {
            id: "s1".into(),
            kind: "subflow".into(),
            subflow: Some("s".into()),
            ..Default::default()
        }];
        f.subflows = vec![Subflow {
            id: "s".into(),
            blocks: vec![Block {
                id: "r".into(),
                kind: "m/resistor".into(),
                ..Default::default()
            }],
            ..Default::default()
        }];
        assert_eq!(document_library(&f, &libs), Some(0));
    }

    /// ADR-0022 stage C: a factor subsystem is one factor outside and
    /// its boundary pins are variables inside — drawn as circles, taken
    /// by any number of inner factors; the palette makes one in a
    /// factor-graph library.
    #[tokio::test(flavor = "current_thread")]
    async fn a_factor_subsystem_is_a_factor_outside_and_its_pins_variables_inside() {
        #[component]
        fn Host() -> Element {
            rsx! {}
        }
        assert_eq!(subsystem_role(Some(&rx_lib())), Some(Role::Factor));
        assert_eq!(subsystem_role(Some(&pin_lib())), None);
        assert_eq!(subsystem_role(None), None);
        let mut dom = VirtualDom::new(Host);
        dom.rebuild_in_place();
        let libs = vec![rx_lib()];
        let pin = |n: &str| Port {
            name: n.into(),
            ty: PortType::Any,
            required: false,
        };
        let mut flow = dom.in_scope(ScopeId::ROOT, || {
            Signal::new_in_scope(Flow::new(), ScopeId::ROOT)
        });
        flow.with_mut(|f| {
            for (id, kind) in [("x", "rx/variable"), ("y", "rx/variable")] {
                f.blocks.push(Block {
                    id: id.into(),
                    kind: kind.into(),
                    ..Default::default()
                });
            }
            f.blocks.push(Block {
                id: "s1".into(),
                kind: "subflow".into(),
                subflow: Some("s".into()),
                ..Default::default()
            });
            f.subflows = vec![Subflow {
                id: "s".into(),
                name: "Noisy".into(),
                blocks: ["n", "m"]
                    .iter()
                    .map(|id| Block {
                        id: (*id).into(),
                        kind: "rx/normal".into(),
                        ..Default::default()
                    })
                    .collect(),
                connections: vec![pin("out"), pin("mean")],
                role: Some(Role::Factor),
                ..Default::default()
            }];
        });
        // Outside: a channel joins one variable.
        assert!(wire(&mut flow, &[], &libs, &end("s1", "out"), &end("x", "x")).0);
        let (ok, why) = wire(&mut flow, &[], &libs, &end("y", "x"), &end("s1", "out"));
        assert!(!ok, "a second variable on a subsystem's channel");
        assert!(why.contains("not a bus"), "{why}");
        // Inside: the boundary pin is a variable — two factors take it,
        // and a factor–factor wire is still refused.
        let inside = vec!["s".to_string()];
        assert!(
            wire(
                &mut flow,
                &inside,
                &libs,
                &end("n", "mean"),
                &end("boundary/mean", "mean")
            )
            .0
        );
        assert!(
            wire(
                &mut flow,
                &inside,
                &libs,
                &end("boundary/mean", "mean"),
                &end("m", "mean")
            )
            .0
        );
        let (ok, why) = wire(
            &mut flow,
            &inside,
            &libs,
            &end("n", "out"),
            &end("m", "out"),
        );
        assert!(!ok, "factor – factor inside");
        assert!(why.contains("factors connect to variables"), "{why}");
        // An inner variable on a boundary pin: two variables (Mistral's
        // review 2026-11-18 asked for the gesture's side of the rule).
        flow.with_mut(|f| {
            f.subflows[0].blocks.push(Block {
                id: "v".into(),
                kind: "rx/variable".into(),
                ..Default::default()
            });
            f.blocks.push(Block {
                id: "g".into(),
                kind: "rx/normal".into(),
                ..Default::default()
            });
        });
        let (ok, why) = wire(
            &mut flow,
            &inside,
            &libs,
            &end("v", "x"),
            &end("boundary/out", "out"),
        );
        assert!(!ok, "an inner variable on a boundary pin");
        assert!(why.contains("variables connect to factors"), "{why}");
        // Outside, the subsystem is a factor: onto another factor, refused.
        let (ok, why) = wire(&mut flow, &[], &libs, &end("s1", "mean"), &end("g", "mean"));
        assert!(!ok, "a factor subsystem onto a factor");
        assert!(why.contains("factors connect to variables"), "{why}");
        // A role-less subsystem's pins stay outside the rule inside too.
        let mut plain = flow.read().subflow("s").unwrap().clone();
        plain.role = None;
        assert_eq!(plain.boundary_role(), None);
        let f = flow.read();
        let scene = subflow_scene(&f, f.subflow("s").unwrap(), &libs, &[]);
        let node = |id: &str| scene.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(
            node("boundary/mean").shape,
            "circle",
            "a boundary pin draws as a variable"
        );
        assert_eq!(node("n").shape, "rect");
    }
}
