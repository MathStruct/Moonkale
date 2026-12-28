//! Vectors: literals, `length`, `getindex` (Design/Array Values). What Julia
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
