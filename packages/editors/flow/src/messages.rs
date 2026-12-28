//! A run's messages on the wires (LT-12, LT-13, LT-19). A message is named by
//! its two ends, `sender>receiver` (ADR-0035), so this finds the wires it
//! crosses: one in the open scope, or several where it goes into subsystems.

use moonkale_ext_api::flow::{Block, Flow, Wire};
use moonkale_live::{ends, End, Number};
use std::collections::{BTreeMap, BTreeSet};

/// The most wires that get a label at once: more would hide the graph.
pub(crate) const LABELS: usize = 100;
/// The most messages one label lists.
pub(crate) const LINES: usize = 4;

/// Messages by their keys, as a run has them at a step.
pub(crate) type Messages = BTreeMap<String, BTreeMap<String, Number>>;

/// One message of a wire's label.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line<'a> {
    /// It runs from the wire's `from` end to its `to` end.
    pub forward: bool,
    /// The shown run's numbers, and the compared run's.
    pub main: Option<&'a BTreeMap<String, Number>>,
    pub other: Option<&'a BTreeMap<String, Number>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WireLabel<'a> {
    pub wire: &'a str,
    pub lines: Vec<Line<'a>>,
    /// Messages the label has no room for.
    pub more: usize,
}

/// What the open scope shows of the messages.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Drawn<'a> {
    pub labels: Vec<WireLabel<'a>>,
    /// Wires with a message that is no number, label or not.
    pub bad: Vec<&'a str>,
    /// Labels that were not drawn because there are too many.
    pub left_out: usize,
    /// Messages whose key fits more than one way through the wires.
    pub ambiguous: usize,
}

/// Which wires are asked for.
pub(crate) struct Asked<'a> {
    /// The subsystem blocks entered, outermost first.
    pub open: &'a [String],
    /// The open scope's wires.
    pub wires: &'a [Wire],
    /// The selected blocks and wires.
    pub blocks: &'a [String],
    pub selected: &'a [String],
    pub all: bool,
}

/// Puts the messages of the shown run, and of the compared one, on the wires.
pub(crate) fn drawn<'a>(
    wiring: &'a Wiring,
    main: &'a Messages,
    other: Option<&'a Messages>,
    asked: &Asked<'a>,
) -> Drawn<'a> {
    let empty = None;
    let keys: BTreeSet<&String> = main
        .keys()
        .chain(other.into_iter().flat_map(|o| o.keys()))
        .collect();
    let mut on: BTreeMap<&str, Vec<Line<'a>>> = BTreeMap::new();
    let mut out = Drawn::default();
    let mut bad = BTreeSet::new();
    for key in keys {
        match wiring.find(key, asked.open) {
            Found::Ambiguous => out.ambiguous += 1,
            Found::Unknown => {}
            Found::On(crossings) => {
                let main = main.get(key).or(empty);
                let other = other.and_then(|o| o.get(key));
                let no_number = main
                    .into_iter()
                    .chain(other)
                    .flat_map(|fields| fields.values())
                    .any(|value| !value.0.is_finite());
                for c in crossings {
                    if no_number {
                        bad.insert(c.wire);
                    }
                    on.entry(c.wire).or_default().push(Line {
                        forward: c.forward,
                        main,
                        other,
                    });
                }
            }
        }
    }
    out.bad = bad.into_iter().collect();
    // Gathered once: with many wires, a search for each would be their square.
    let blocks: BTreeSet<&str> = asked.blocks.iter().map(String::as_str).collect();
    let mut selected: BTreeSet<&str> = asked.selected.iter().map(String::as_str).collect();
    if !blocks.is_empty() {
        let at_them = asked.wires.iter().filter(|w| {
            blocks.contains(w.from_block.as_str()) || blocks.contains(w.to_block.as_str())
        });
        selected.extend(at_them.map(|w| w.id.as_str()));
    }
    let chosen = |wire: &str| selected.contains(wire);
    // The chosen wires first, so that the limit never hides them.
    let (mut shown, rest): (Vec<_>, Vec<_>) = on.into_iter().partition(|(wire, _)| chosen(wire));
    if asked.all {
        shown.extend(rest);
    }
    out.left_out = shown.len().saturating_sub(LABELS);
    out.labels = shown
        .into_iter()
        .take(LABELS)
        .map(|(wire, mut lines)| {
            let more = lines.len().saturating_sub(LINES);
            lines.truncate(LINES);
            WireLabel { wire, lines, more }
        })
        .collect();
    out
}

/// The arrow from where a message comes to where it goes, as they are drawn.
pub(crate) fn arrow(from: [f32; 2], to: [f32; 2]) -> &'static str {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    match (dx.abs() >= dy.abs(), dx >= 0.0, dy >= 0.0) {
        (true, true, _) => "→",
        (true, false, _) => "←",
        (false, _, true) => "↓",
        (false, _, false) => "↑",
    }
}

/// The ids of the boundary pseudo-blocks begin so (ADR-0021 §3).
const BOUNDARY: &str = "boundary/";
/// How deep subsystems are followed: one may hold itself.
const DEPTH: usize = 8;
/// The most ways through the wires that are followed.
const CONNECTIONS: usize = 20_000;

/// A wire drawn in one scope: the subsystem blocks entered to see it.
#[derive(Clone, Debug, PartialEq)]
struct Segment {
    scope: Vec<String>,
    wire: String,
    /// The wire's `from` end is towards the connection's first end.
    from_first: bool,
}

/// An end a message can name.
#[derive(Clone, Debug, PartialEq)]
struct Leaf {
    block: String,
    port: String,
}

impl Leaf {
    fn is(&self, end: End<'_>) -> bool {
        self.block == end.block && end.port.is_none_or(|port| port == self.port)
    }
}

/// Two ends that wires join, and the wires on the way.
#[derive(Debug)]
struct Connection {
    ends: [Leaf; 2],
    segments: Vec<Segment>,
}

/// Every pair of ends the flow's wires join, found by the blocks' paths.
#[derive(Default)]
pub(crate) struct Wiring {
    connections: Vec<Connection>,
    by_blocks: BTreeMap<(String, String), Vec<usize>>,
}

/// Where a message stands on a wire of the open scope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Crossing<'a> {
    pub wire: &'a str,
    /// It runs from the wire's `from` end to its `to` end.
    pub forward: bool,
}

/// What a key comes to in the open scope.
#[derive(Debug, PartialEq)]
pub(crate) enum Found<'a> {
    /// On these wires of the scope; none if it does not pass through it.
    On(Vec<Crossing<'a>>),
    /// More than one way fits it, so it is drawn on none.
    Ambiguous,
    /// No wire joins such ends.
    Unknown,
}

fn path(scope: &[String], block: &str) -> String {
    let mut path = scope.join("/");
    if !path.is_empty() {
        path.push('/');
    }
    path.push_str(block);
    path
}

/// The blocks and wires of the subflow that `block` renders, if it does.
fn inside<'a>(flow: &'a Flow, block: &Block) -> Option<(&'a [Block], &'a [Wire])> {
    let sub = flow.subflow(block.subflow.as_deref()?)?;
    Some((&sub.blocks, &sub.wires))
}

/// The leaf ends behind `port` of a block in `scope`, through the boundaries
/// of subsystems, with the wires on the way.
fn leaves(
    flow: &Flow,
    scope: &[String],
    blocks: &[Block],
    (block, port): (&str, &str),
    first: bool,
    budget: &mut usize,
) -> Vec<(Leaf, Vec<Segment>)> {
    let here = || Leaf {
        block: path(scope, block),
        port: port.into(),
    };
    let Some(found) = blocks.iter().find(|b| b.id == block) else {
        return Vec::new();
    };
    let Some((inner_blocks, inner_wires)) = inside(flow, found) else {
        return vec![(here(), Vec::new())];
    };
    if scope.len() >= DEPTH {
        return Vec::new();
    }
    let mut scope = scope.to_vec();
    scope.push(block.into());
    let pin = format!("{BOUNDARY}{port}");
    let mut out = Vec::new();
    for w in inner_wires {
        let (other, inner_is_from) = if w.from_block == pin {
            ((w.to_block.as_str(), w.to_port.as_str()), false)
        } else if w.to_block == pin {
            ((w.from_block.as_str(), w.from_port.as_str()), true)
        } else {
            continue;
        };
        if other.0.starts_with(BOUNDARY) || *budget == 0 {
            continue;
        }
        *budget -= 1;
        for (leaf, mut segments) in leaves(flow, &scope, inner_blocks, other, first, budget) {
            segments.push(Segment {
                scope: scope.clone(),
                wire: w.id.clone(),
                // The inner end of this wire is on the leaf's side.
                from_first: inner_is_from == first,
            });
            out.push((leaf, segments));
        }
    }
    out
}

impl Wiring {
    pub(crate) fn new(flow: &Flow) -> Self {
        let mut wiring = Self::default();
        let mut budget = CONNECTIONS;
        wiring.walk(flow, &[], &flow.blocks, &flow.wires, &mut budget);
        wiring
    }

    fn walk(
        &mut self,
        flow: &Flow,
        scope: &[String],
        blocks: &[Block],
        wires: &[Wire],
        budget: &mut usize,
    ) {
        for w in wires {
            if w.from_block.starts_with(BOUNDARY) || w.to_block.starts_with(BOUNDARY) {
                continue;
            }
            let own = Segment {
                scope: scope.to_vec(),
                wire: w.id.clone(),
                from_first: true,
            };
            let from = (w.from_block.as_str(), w.from_port.as_str());
            let to = (w.to_block.as_str(), w.to_port.as_str());
            let subsystem = [from, to]
                .iter()
                .any(|end| blocks.iter().any(|b| b.id == end.0 && b.subflow.is_some()));
            // A program may name a subsystem itself, as one factor.
            if subsystem {
                let leaf = |(block, port): (&str, &str)| Leaf {
                    block: path(scope, block),
                    port: port.into(),
                };
                self.add([leaf(from), leaf(to)], vec![own.clone()]);
            }
            let firsts = leaves(flow, scope, blocks, from, true, budget);
            let seconds = leaves(flow, scope, blocks, to, false, budget);
            for (a, on_a) in &firsts {
                for (b, on_b) in &seconds {
                    // Already there under the subsystem's own name.
                    let outer = on_a.is_empty() && on_b.is_empty() && subsystem;
                    if outer || *budget == 0 {
                        continue;
                    }
                    *budget -= 1;
                    let mut segments = vec![own.clone()];
                    segments.extend(on_a.iter().chain(on_b).cloned());
                    self.add([a.clone(), b.clone()], segments);
                }
            }
        }
        if scope.len() >= DEPTH {
            return;
        }
        for block in blocks {
            let Some((inner_blocks, inner_wires)) = inside(flow, block) else {
                continue;
            };
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let mut scope = scope.to_vec();
            scope.push(block.id.clone());
            self.walk(flow, &scope, inner_blocks, inner_wires, budget);
        }
    }

    fn add(&mut self, ends: [Leaf; 2], segments: Vec<Segment>) {
        let i = self.connections.len();
        let [a, b] = [ends[0].block.clone(), ends[1].block.clone()];
        let pair = if a <= b { (a, b) } else { (b, a) };
        self.by_blocks.entry(pair).or_default().push(i);
        self.connections.push(Connection { ends, segments });
    }

    /// Where the message named `key` stands in the scope `open`.
    pub(crate) fn find(&self, key: &str, open: &[String]) -> Found<'_> {
        let Some((sender, receiver)) = ends(key) else {
            return Found::Unknown;
        };
        let (a, b) = (sender.block.to_string(), receiver.block.to_string());
        let pair = if a <= b { (a, b) } else { (b, a) };
        let mut fitting = self
            .by_blocks
            .get(&pair)
            .into_iter()
            .flatten()
            .filter_map(|i| {
                let c = &self.connections[*i];
                if c.ends[0].is(sender) && c.ends[1].is(receiver) {
                    Some((c, true))
                } else if c.ends[1].is(sender) && c.ends[0].is(receiver) {
                    Some((c, false))
                } else {
                    None
                }
            });
        let Some((connection, from_first_end)) = fitting.next() else {
            return Found::Unknown;
        };
        if fitting.next().is_some() {
            return Found::Ambiguous;
        }
        let on = connection
            .segments
            .iter()
            .filter(|s| s.scope == open)
            .map(|s| Crossing {
                wire: &s.wire,
                forward: s.from_first == from_first_end,
            });
        Found::On(on.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_ext_api::flow::Subflow;

    fn block(id: &str, subflow: Option<&str>) -> Block {
        Block {
            id: id.into(),
            subflow: subflow.map(Into::into),
            ..Default::default()
        }
    }

    fn wire(id: &str, from: (&str, &str), to: (&str, &str)) -> Wire {
        Wire {
            id: id.into(),
            from_block: from.0.into(),
            from_port: from.1.into(),
            to_block: to.0.into(),
            to_port: to.1.into(),
            direction: None,
        }
    }

    /// `x` joined to `f` twice, and to the pin `p` of `s`, inside which `p`
    /// goes to `g`; inside, `g` also has its own `y`.
    fn flow() -> Flow {
        Flow {
            blocks: vec![block("x", None), block("f", None), block("s", Some("sub"))],
            wires: vec![
                wire("w1", ("f", "prior"), ("x", "v")),
                wire("w2", ("f", "like"), ("x", "v")),
                wire("w3", ("x", "v"), ("s", "p")),
            ],
            subflows: vec![Subflow {
                id: "sub".into(),
                blocks: vec![block("g", None), block("y", None)],
                wires: vec![
                    wire("i1", ("g", "a"), ("boundary/p", "p")),
                    wire("i2", ("y", "v"), ("g", "b")),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn on<'a>(found: Found<'a>) -> Vec<(&'a str, bool)> {
        match found {
            Found::On(on) => on.into_iter().map(|c| (c.wire, c.forward)).collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_port_tells_two_wires_between_two_blocks_apart() {
        let flow = flow();
        let wiring = Wiring::new(&flow);
        assert_eq!(wiring.find("x>f", &[]), Found::Ambiguous);
        assert_eq!(on(wiring.find("f#prior>x", &[])), [("w1", true)]);
        assert_eq!(on(wiring.find("x>f#like", &[])), [("w2", false)]);
        for key in ["x>nowhere", "f>f", "x", "f#no>x"] {
            assert_eq!(wiring.find(key, &[]), Found::Unknown, "{key}");
        }
    }

    #[test]
    fn a_message_into_a_subsystem_is_on_the_wire_outside_and_the_one_inside() {
        let flow = flow();
        let wiring = Wiring::new(&flow);
        let open = ["s".to_string()];
        assert_eq!(on(wiring.find("x>s/g", &[])), [("w3", true)]);
        // Inside it runs from the boundary pin to `g`: the wire's `to` to its `from`.
        assert_eq!(on(wiring.find("x>s/g", &open)), [("i1", false)]);
        assert_eq!(on(wiring.find("s/g>x", &[])), [("w3", false)]);
        assert_eq!(on(wiring.find("s/g>x", &open)), [("i1", true)]);
        // The subsystem as one factor, and a wire that is only inside.
        assert_eq!(on(wiring.find("x>s", &[])), [("w3", true)]);
        assert!(on(wiring.find("x>s", &open)).is_empty());
        assert_eq!(on(wiring.find("s/y>s/g", &open)), [("i2", true)]);
        assert!(on(wiring.find("s/y>s/g", &[])).is_empty());
    }

    fn messages(keys: &[(&str, f64)]) -> Messages {
        keys.iter()
            .map(|(key, v)| (key.to_string(), [("mean".to_string(), Number(*v))].into()))
            .collect()
    }

    #[test]
    fn labels_are_of_the_chosen_wires_unless_all_are_asked_for() {
        let flow = flow();
        let wiring = Wiring::new(&flow);
        let main = messages(&[("f#prior>x", 1.0), ("x>f#prior", f64::NAN), ("x>f", 0.0)]);
        let other = messages(&[("x>s/g", 2.0)]);
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (blocks, wires, none) = (ids(&["s"]), ids(&["w1"]), ids(&[]));
        let ask = |blocks, selected, all| Asked {
            open: &[],
            wires: &flow.wires,
            blocks,
            selected,
            all,
        };
        let labelled = |asked: &Asked<'_>| {
            let drawn = drawn(&wiring, &main, Some(&other), asked);
            assert_eq!((drawn.bad.clone(), drawn.ambiguous), (vec!["w1"], 1));
            drawn
                .labels
                .iter()
                .map(|l| l.wire.to_string())
                .collect::<Vec<_>>()
        };
        assert!(labelled(&ask(&none, &none, false)).is_empty());
        assert_eq!(labelled(&ask(&none, &wires, false)), ["w1"]);
        assert_eq!(labelled(&ask(&blocks, &none, false)), ["w3"]);
        assert_eq!(labelled(&ask(&none, &none, true)), ["w1", "w3"]);
    }

    #[test]
    fn too_many_labels_are_counted_and_the_chosen_ones_stay() {
        let mut flow = Flow::default();
        for i in 0..LABELS + 7 {
            flow.blocks.push(block(&format!("a{i:03}"), None));
            flow.blocks.push(block(&format!("b{i:03}"), None));
            let ends = (format!("a{i:03}"), format!("b{i:03}"));
            flow.wires
                .push(wire(&format!("w{i:03}"), (&ends.0, "o"), (&ends.1, "i")));
        }
        let wiring = Wiring::new(&flow);
        let keys: Vec<_> = (0..LABELS + 7)
            .map(|i| format!("a{i:03}>b{i:03}"))
            .collect();
        let main = messages(&keys.iter().map(|k| (k.as_str(), 1.0)).collect::<Vec<_>>());
        let selected = vec![format!("w{:03}", LABELS + 6)];
        let asked = Asked {
            open: &[],
            wires: &flow.wires,
            blocks: &[],
            selected: &selected,
            all: true,
        };
        let drawn = drawn(&wiring, &main, None, &asked);
        assert_eq!((drawn.labels.len(), drawn.left_out), (LABELS, 7));
        assert_eq!(drawn.labels[0].wire, selected[0]);
    }

    #[test]
    fn an_arrow_points_where_the_message_goes() {
        assert_eq!(arrow([0.0, 0.0], [10.0, 3.0]), "→");
        assert_eq!(arrow([10.0, 0.0], [0.0, 0.0]), "←");
        assert_eq!(arrow([0.0, 0.0], [1.0, 9.0]), "↓");
        assert_eq!(arrow([0.0, 9.0], [1.0, 0.0]), "↑");
    }

    #[test]
    fn a_subsystem_that_holds_itself_ends() {
        let flow = Flow {
            blocks: vec![block("x", None), block("s", Some("sub"))],
            wires: vec![wire("w", ("x", "v"), ("s", "p"))],
            subflows: vec![Subflow {
                id: "sub".into(),
                blocks: vec![block("s", Some("sub"))],
                wires: vec![wire("i", ("s", "p"), ("boundary/p", "p"))],
                ..Default::default()
            }],
            ..Default::default()
        };
        let wiring = Wiring::new(&flow);
        assert_eq!(on(wiring.find("x>s", &[])), [("w", true)]);
    }
}
