//! The Lenticulum block kinds: a factor graph for
//! [Lenticulum.jl](https://github.com/MathStruct/Lenticulum.jl) with the
//! factors whose answers are exact — a Gaussian prior, a linear-Gaussian
//! relation and a sum. Variables are scalars. A wire may carry a direction
//! (Moonkale ADR-0022, amendment): messages then travel only that way.

use moonkale_ext_api::flow::{
    Anchor, BlockKind, FlowLibrary, Param, ParamKind, Port, PortType, Role, Side, Symbol,
};

fn pin(name: &str) -> Port {
    Port {
        name: name.into(),
        ty: PortType::Any,
        required: true,
    }
}

fn param(name: &str, kind: ParamKind, default: &str) -> Param {
    Param {
        name: name.into(),
        kind,
        default: default.into(),
    }
}

fn factor(
    id: &str,
    name: &str,
    description: &str,
    pins: &[(&str, Side, f32)],
    params: &[(&str, &str)],
    glyph: &str,
    caption: &str,
) -> BlockKind {
    BlockKind {
        id: id.into(),
        name: name.into(),
        category: "factors".into(),
        description: description.into(),
        connections: pins.iter().map(|(p, ..)| pin(p)).collect(),
        params: params
            .iter()
            .map(|(n, d)| param(n, ParamKind::Float, d))
            .collect(),
        role: Some(Role::Factor),
        directed: true,
        symbol: Some(Symbol {
            width: 44.0,
            height: 32.0,
            path: format!("M 0 0 H 44 V 32 H 0 Z {glyph}"),
            // What a factor relates stands on the left, what it gives on
            // the right, so a chain reads left to right and its wires do
            // not run back over it.
            anchors: pins
                .iter()
                .map(|&(port, side, offset)| Anchor {
                    port: port.into(),
                    side,
                    offset,
                })
                .collect(),
        }),
        caption: Some(caption.into()),
        ..Default::default()
    }
}

pub fn library() -> FlowLibrary {
    FlowLibrary {
        id: "lenticulum",
        name: "Lenticulum",
        language: "julia",
        codegen: Some(crate::lenticulum_codegen::generate),
        blocks: vec![
            BlockKind {
                id: "variable".into(),
                name: "Variable".into(),
                category: "variables".into(),
                description: "A scalar random variable: name it; give it a number to observe it, or one number per plate member.".into(),
                connections: vec![pin("x")],
                params: vec![
                    param("name", ParamKind::Text, "x"),
                    param("data", ParamKind::Text, ""),
                ],
                role: Some(Role::Variable),
                ..Default::default()
            },
            factor(
                "prior",
                "Gaussian prior",
                "A Gaussian prior on x, with its mean and variance.",
                &[("x", Side::Right, 0.5)],
                &[("mean", "0.0"), ("variance", "1.0")],
                // The bell.
                "M 6 26 C 15 26, 16 6, 22 6 C 28 6, 29 26, 38 26",
                "{x} ~ N({mean}, {variance})",
            ),
            factor(
                "linear",
                "Linear-Gaussian",
                "y = A x + b + noise, the noise Gaussian with this variance.",
                &[("x", Side::Left, 0.5), ("y", Side::Right, 0.5)],
                &[("A", "1.0"), ("b", "0.0"), ("noise", "0.1")],
                // A slope.
                "M 8 25 L 36 7",
                "{y} = {A} {x} + {b} ± {noise}",
            ),
            factor(
                "sum",
                "Sum",
                "z = x + y, exactly.",
                &[
                    ("x", Side::Left, 0.25),
                    ("y", Side::Left, 0.75),
                    ("z", Side::Right, 0.5),
                ],
                &[],
                // A plus.
                "M 22 8 V 24 M 14 16 H 30",
                "{z} = {x} + {y}",
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each factor's last channel is what it gives: it alone is on the right.
    #[test]
    fn a_factor_gives_to_the_right() {
        for kind in library().blocks.iter().filter(|b| b.directed) {
            let symbol = kind.symbol.as_ref().expect("a factor has a symbol");
            let right: Vec<&str> = symbol
                .anchors
                .iter()
                .filter(|a| a.side == Side::Right)
                .map(|a| a.port.as_str())
                .collect();
            let last = &kind.connections.last().expect("a channel").name;
            assert_eq!(right, [last.as_str()], "{}", kind.id);
            assert_eq!(symbol.anchors.len(), kind.connections.len(), "{}", kind.id);
        }
    }
}
