//! Flows that Julia wrote (`Moonkale.write_flow` of Mycelium graphs, committed
//! in `Moonkale.jl/test/fixtures`; `test/mycelium.jl` there checks that Julia
//! still writes them) open with the Lenticulum library: every node and every
//! edge of the graph is there (Moonkale WP-09d, LT-04).

use moonkale_ext_api::flow::{validate, Direction, Flow};
use moonkale_ext_lux::lenticulum_library;

fn flow(text: &str) -> Flow {
    Flow::parse(text).expect("Julia writes a flow")
}

fn kinds(f: &Flow) -> Vec<&str> {
    f.blocks.iter().map(|b| b.kind.as_str()).collect()
}

/// `level` with a prior, seen three times in a plate: per replica one observed
/// variable and one linear factor. The data factors are the variable's data.
#[test]
fn a_graph_with_a_plate_opens_whole_and_generates_again() {
    let f = flow(include_str!(
        "../Moonkale.jl/test/fixtures/plated.flow.json"
    ));
    let lib = lenticulum_library();
    assert_eq!(validate(&f, std::slice::from_ref(&lib)), vec![]);
    assert_eq!(
        kinds(&f),
        [
            "lenticulum/variable",
            "lenticulum/variable",
            "lenticulum/prior",
            "lenticulum/linear"
        ]
    );
    assert_eq!(f.wires.len(), 3);
    assert_eq!(f.wires[2].direction, Some(Direction::Emitting));
    assert_eq!(f.plates.len(), 1);
    assert_eq!(f.plates[0].size().unwrap(), Some(3));
    let in_plate: Vec<&str> = f
        .blocks
        .iter()
        .filter(|b| b.plate.is_some())
        .map(|b| b.id.as_str())
        .collect();
    assert_eq!(in_plate, ["v2", "f2"]);
    // Laid out: no two blocks on one place.
    for (i, a) in f.blocks.iter().enumerate() {
        assert!(f.blocks[i + 1..].iter().all(|b| (a.x, a.y) != (b.x, b.y)));
    }

    let program = (lib.codegen.unwrap())(&f, &lib).expect("generates").text;
    for line in [
        "data_y = [1.0, 2.0, 3.0]\n",
        "plate!(b, :plate_1, 3) do p, i\n",
        "    connect!(p, :linear_1, :x, :level)\n",
        "    connect!(p, :linear_1, :y, :y; direction = Emitting())\n",
    ] {
        assert!(program.contains(line), "{line}\n{program}");
    }
}

/// Two of the graph's factors have no block: they are there with their wires,
/// and the editor names them.
#[test]
fn a_factor_without_a_block_is_named_not_dropped() {
    let f = flow(include_str!("../Moonkale.jl/test/fixtures/mixed.flow.json"));
    let lib = lenticulum_library();
    assert_eq!((f.blocks.len(), f.wires.len()), (9, 10));
    let issues = validate(&f, std::slice::from_ref(&lib));
    assert_eq!(
        issues
            .iter()
            .map(|i| i.message.as_str())
            .collect::<Vec<_>>(),
        [
            "unknown block kind mycelium/FunctionFactor (is its extension enabled?)",
            "unknown block kind mycelium/SumFactor (is its extension enabled?)",
        ]
    );
    for (issue, name) in issues.iter().zip(["curve", "weighted"]) {
        assert_eq!(f.block(&issue.about).unwrap().params["name"], name);
    }
    assert!((lib.codegen.unwrap())(&f, &lib).is_err());
}
