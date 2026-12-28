//! Vectors: literals, `length`, `getindex`, and matrices (Design/Array Values). What Julia
//! 1.13 gives for the same expressions is said beside the expected values.

use std::collections::HashMap;

use sophia_hash::{Digest, Record};
use sophialang_core::{Definition, INDEX_ID, normalise_batch};
use sophialang_eval::{EvalError, Limits, Records, Run, eval};
use sophialang_syntax::{EmptyEnv, parse_text};

const PRELUDE: &str = "
data Index :: Type
    offset :: Int64 --> Index
end

data List :: Type --> Type
    nil :: {A::Type} --> List(A)
    cons :: {A::Type} --> A --> List(A) --> List(A)
end

function sum_from(d::Vector(Float64), k::Int64, s::Float64)::Float64
    match k < length(d) :: Bool
        true => sum_from(d, k + 1, s + @prim(log_float)(d[Index.offset(k)]))
        false => s
    end
end
";

fn run(ty: &str, e: &str, limits: Limits) -> Result<Run, EvalError> {
    let text = format!("{PRELUDE}\nconst it::{ty} = {e}\n");
    let (items, _) = parse_text(&EmptyEnv, "", &text, Default::default())
        .unwrap_or_else(|d| panic!("{d:?}\n{text}"));
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    let records: Vec<Record> = normalise_batch(&defs, &mut Default::default()).unwrap();
    let ids: HashMap<String, Digest> = items
        .iter()
        .zip(&records)
        .map(|(i, r)| (i.name().to_string(), r.id))
        .collect();
    // The type the interpreter knows positions by is this one.
    assert_eq!(ids["Index"].to_hex(), INDEX_ID);
    let store =
        Records::new(&records).with_names(ids.iter().map(|(n, id)| (*id, n.clone())).collect());
    eval(&store, &ids["it"], limits).map_err(|f| f.error)
}

fn value(e: &str) -> String {
    run("Any", e, Limits::default())
        .unwrap_or_else(|x| panic!("{e}: {x}"))
        .text
}

fn error(e: &str) -> EvalError {
    match run("Any", e, Limits::default()) {
        Ok(r) => panic!("{e} gave {}", r.text),
        Err(x) => x,
    }
}

#[test]
fn literals() {
    assert_eq!(value("[1.0, 2.0]"), "[1.0, 2.0]");
    assert_eq!(value("[1, 2, 3,]"), "[1, 2, 3]");
    assert_eq!(value("[\n  [1.0],\n  [2.0]\n]"), "[[1.0], [2.0]]");
    // Julia: `Any[]`.
    assert_eq!(value("[]"), "Any[]");
    assert_eq!(value("Float64[]"), "Float64[]");
    assert_eq!(value("Float64[1.0, 2.0]"), "[1.0, 2.0]");
    assert_eq!(value("Any[1, 2.0]"), "Any[1, 2.0]");
    assert_eq!(value("Vector(Int64)[[1]]"), "[[1]]");
    assert_eq!(value("List(Int64)[]"), "List(Int64)[]");
}

#[test]
fn elements_of_two_types_are_refused() {
    // Julia promotes the first to `Float64`, and gives `Any` for the second.
    assert!(matches!(error("[1, 2.0]"), EvalError::MixedElements(_)));
    assert!(matches!(error("[1, \"a\"]"), EvalError::MixedElements(_)));
    assert!(matches!(error("[[1], [1.0]]"), EvalError::MixedElements(_)));
    // `[]` is of `Any`, whatever stands beside it.
    assert!(matches!(error("[[1], []]"), EvalError::MixedElements(_)));
    // Julia converts; here there is no conversion.
    assert_eq!(
        error("Float64[1]"),
        EvalError::NotAnElement {
            value: "1".into(),
            of: "Float64".into()
        }
    );
    assert!(matches!(
        error("Vector(Float64)[[1]]"),
        EvalError::NotAnElement { .. }
    ));
}

#[test]
fn a_type_that_a_run_does_not_see_whole() {
    // `List` erases its argument, so a run cannot tell two lists apart.
    assert!(matches!(
        error("[List.nil(Int64)]"),
        EvalError::UnknownElement(_)
    ));
    assert!(matches!(error("[sum_from]"), EvalError::UnknownElement(_)));
    // Written out, the type is what the vector says.
    assert_eq!(value("List(Int64)[List.nil(Int64)]"), "[nil]");
    assert_eq!(value("Any[List.nil(Int64)]"), "Any[nil]");
    assert!(matches!(
        error("Int64[List.nil(Int64)]"),
        EvalError::NotAnElement { .. }
    ));
}

#[test]
fn length_and_getindex() {
    assert_eq!(value("length([1.0, 2.0])"), "2");
    assert_eq!(value("length([])"), "0");
    assert_eq!(value("[1.0, 2.0][Index.offset(0)]"), "1.0");
    assert_eq!(value("getindex([1.0, 2.0], Index.offset(1))"), "2.0");
    assert_eq!(
        value("[[1], [2, 3]][Index.offset(1)][Index.offset(0)]"),
        "2"
    );
    // Julia: `BoundsError` at 0 and at 3.
    assert_eq!(
        error("[1.0, 2.0][Index.offset(2)]"),
        EvalError::Bounds {
            position: 3,
            length: 2
        }
    );
    assert_eq!(
        error("[1.0, 2.0][Index.offset((-1))]"),
        EvalError::Bounds {
            position: 0,
            length: 2
        }
    );
    assert!(matches!(error("[1.0][1]"), EvalError::NotAnIndex(_)));
    assert!(matches!(error("[1.0][0x1]"), EvalError::NotAnIndex(_)));
}

#[test]
fn equality_is_by_element() {
    assert_eq!(value("[1.0, 2.0] == [1.0, 2.0]"), "true");
    assert_eq!(value("[1.0] == [1.0, 2.0]"), "false");
    assert_eq!(value("[[1], [2]] == [[1], [3]]"), "false");
    // Julia: `false`.
    assert_eq!(value("[NaN] == [NaN]"), "false");
    // Julia says `true` for `[1] == [1.0]`: refused here.
    assert!(matches!(error("[1] == [1.0]"), EvalError::Operands { .. }));
}

#[test]
fn a_sum_over_a_diagonal() {
    // Julia 1.13.4: `s = 0.0; for i in 1:3; s += log(x[i]); end; 2s` for
    // `x = [1.0, 2.0, 3.0]` gives 3.58351893845611.
    assert_eq!(
        value("2.0 * sum_from([1.0, 2.0, 3.0], 0, 0.0)"),
        "3.58351893845611"
    );
}

#[test]
fn every_element_counts_against_the_limits() {
    let few = Limits {
        values: 3,
        ..Limits::default()
    };
    assert!(matches!(
        run("Any", "[1, 2, 3, 4]", few),
        Err(EvalError::Memory(3))
    ));
    let steps = |e| run("Any", e, Limits::default()).unwrap().steps;
    assert!(steps("[1, 2, 3, 4]") > steps("[1]") + 3);
}

/// Two rows and three columns.
const SIX: &str = "reshape([1, 2, 3, 4, 5, 6], 2, 3)";

/// The element at a row and a column counted from 0.
fn at(row: i64, column: i64) -> String {
    format!("{SIX}[Index.offset(({row})), Index.offset(({column}))]")
}

/// The values are those of Julia 1.13.1, positions one higher.
#[test]
fn a_matrix_is_column_major() {
    let rows = [["1", "3", "5"], ["2", "4", "6"]];
    for (i, row) in rows.iter().enumerate() {
        for (j, x) in row.iter().enumerate() {
            assert_eq!(value(&at(i as i64, j as i64)), *x, "{i}, {j}");
        }
    }
    let size = |d: i64| value(&format!("size({SIX}, {d})"));
    assert_eq!([1, 2, 3, 9].map(size), ["2", "3", "1", "1"]);
    // Julia: `BoundsError`.
    assert_eq!(error(&format!("size({SIX}, 0)")), EvalError::Dimension(0));
    assert_eq!(value(&format!("length({SIX})")), "6");
}

/// Each index is checked against its own dimension: `(3, 1)` is not the third
/// element. Julia: `BoundsError` for each.
#[test]
fn both_indices_are_checked() {
    for (row, column) in [
        (2, 0),
        (0, 3),
        (-1, 0),
        (0, -1),
        (2, 3),
        (-1, 1),
        (1, i64::MAX),
    ] {
        let expected = EvalError::MatrixBounds {
            row: row + 1,
            column: column.saturating_add(1),
            rows: 2,
            columns: 3,
        };
        assert_eq!(error(&at(row, column)), expected);
    }
    for index in ["1, 1", "Index.offset(0), 1", "0x1, Index.offset(0)"] {
        let e = error(&format!("{SIX}[{index}]"));
        assert!(matches!(e, EvalError::NotAnIndex(_)), "{index}: {e}");
    }
    // A method may take these.
    for index in ["Index.offset(0)", "Index.offset(0), \"a\"", "1, \"a\""] {
        let e = error(&format!("{SIX}[{index}]"));
        assert!(matches!(e, EvalError::NoGeneric(_)), "{index}: {e}");
    }
}

/// Julia: `DimensionMismatch` for the first two, `ArgumentError` for the rest.
#[test]
fn a_shape_has_as_many_places_as_there_are_elements() {
    for (elements, rows, columns) in [
        ("[1, 2, 3]", 2, 2),
        ("[1, 2, 3]", 1, 2),
        ("[1, 2]", -1, -2),
        ("[]", -1, 0),
        ("[]", 0, -1),
        ("[]", 0, i64::MAX),
        // The products are 0 when they wrap around.
        ("[]", 1_i64 << 32, 1 << 32),
        ("[1, 2]", (1_i64 << 62) + 1, 2),
    ] {
        let e = error(&format!("reshape({elements}, ({rows}), ({columns}))"));
        assert!(matches!(e, EvalError::Shape { .. }), "{e}");
    }
    // Julia: `(0, 1099511627776)`.
    let wide = "reshape(Float64[], 0, 1099511627776)";
    assert_eq!(value(&format!("size({wide}, 2)")), "1099511627776");
    assert_eq!(value(&format!("length({wide})")), "0");
    assert_eq!(value("size(reshape(Float64[], 5, 0), 1)"), "5");
}

#[test]
fn a_matrix_is_shown_as_it_is_made() {
    assert_eq!(value(SIX), SIX);
    assert_eq!(value("reshape([], 0, 2)"), "reshape(Any[], 0, 2)");
    assert_eq!(value("[reshape([1.0], 1, 1)]"), "[reshape([1.0], 1, 1)]");
    // Its type is known whole, also when it is empty.
    let of = "Matrix(Float64)";
    assert_eq!(value(&format!("{of}[]")), "Matrix(Float64)[]");
    let empty = "reshape(Float64[], 0, 0)";
    assert_eq!(value(&format!("{of}[{empty}]")), format!("[{empty}]"));
    for other in ["reshape([1], 1, 1)", "[1.0]"] {
        let e = error(&format!("{of}[{other}]"));
        assert!(matches!(e, EvalError::NotAnElement { .. }), "{e}");
    }
}

/// Julia's answers, but for the last three, which it says `false` or `true` to.
#[test]
fn matrices_are_equal_by_shape_and_elements() {
    let eq = |a: &str, b: &str| format!("reshape({a}) == reshape({b})");
    assert_eq!(value(&eq("[1, 2], 1, 2", "[1, 2], 1, 2")), "true");
    assert_eq!(value(&eq("[1, 2], 1, 2", "[1, 3], 1, 2")), "false");
    assert_eq!(value(&eq("[1, 2], 1, 2", "[1, 2], 2, 1")), "false");
    assert_eq!(value(&eq("Int64[], 0, 5", "Int64[], 0, 4")), "false");
    assert_eq!(value(&eq("[NaN], 1, 1", "[NaN], 1, 1")), "false");
    for refused in [
        eq("[1], 1, 1", "[1.0], 1, 1"),
        "[1] == reshape([1], 1, 1)".into(),
        "reshape([1], 1, 1) == [1]".into(),
    ] {
        let e = error(&refused);
        assert!(matches!(e, EvalError::Operands { .. }), "{refused}: {e}");
    }
}

/// Nine: five arguments, two elements, the vector and the type `Int64`. The
/// matrix is the tenth.
#[test]
fn a_matrix_counts_against_the_limits() {
    let least = |e: &str| {
        let ends = |values: &usize| {
            let limits = Limits {
                values: *values,
                ..Limits::default()
            };
            !matches!(run("Any", e, limits), Err(EvalError::Memory(_)))
        };
        (1..100).find(ends).unwrap()
    };
    // The first stops for its shape, just before it would make the matrix.
    let made = ["reshape([1, 2], 1, 3)", "reshape([1, 2], 1, 2)"].map(least);
    assert_eq!(made, [9, 10]);
}
