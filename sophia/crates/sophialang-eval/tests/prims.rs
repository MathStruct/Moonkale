//! The interpreter runs primitives, and its version covers what they mean.

use sophia_hash::Record;
use sophialang_core::prims::{PRIMS, PrimType, PrimValue, apply};
use sophialang_core::{Definition, normalise_batch};
use sophialang_eval::{EvalError, Limits, Outcome, Records, VERSION, eval, run_test};
use sophialang_syntax::{EmptyEnv, parse_text};

/// The value of the constant `it`, of the type `ty`.
fn value(ty: &str, e: &str) -> Result<String, EvalError> {
    let text = format!("const it::{ty} = {e}\n");
    let (items, _) = parse_text(&EmptyEnv, "", &text, Default::default())
        .unwrap_or_else(|d| panic!("{d:?}\n{text}"));
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    let records: Vec<Record> = normalise_batch(&defs, &mut Default::default()).unwrap();
    eval(&Records::new(&records), &records[0].id, Limits::default())
        .map(|r| r.text)
        .map_err(|f| f.error)
}

#[test]
fn a_primitive_runs() {
    let ok = |ty, e: &str| value(ty, e).unwrap();
    assert_eq!(
        ok("Int64", "@prim(add_int)(9223372036854775807, 1)"),
        "-9223372036854775808"
    );
    assert_eq!(ok("Int64", "@prim(neg_int)(5)"), "-5");
    assert_eq!(ok("Bool", "@prim(slt_int)(2, 1)"), "false");
    assert_eq!(ok("Float64", "@prim(log_float)(1.0)"), "0.0");
    assert_eq!(ok("Float64", "@prim(sqrt_float)(4.0)"), "2.0");
    assert_eq!(
        ok("Float64", "@prim(sqrt_float)(@prim(sub_float)(0.0, 1.0))"),
        "NaN"
    );
    // Order of the operands, and a partial application.
    assert_eq!(ok("Int64", "@prim(sub_int)(10, 3)"), "7");
    assert_eq!(ok("Int64", "@prim(sub_int)(10)(3)"), "7");
    assert_eq!(ok("Int64", "@prim(sub_int)(10)"), "<function>");
}

#[test]
fn wrong_operands_and_unstated_primitives_stop_the_run() {
    for e in [
        "@prim(add_int)(1, 1.0)",
        "@prim(log_float)(1)",
        "@prim(add_float)(true, 1.0)",
    ] {
        let error = value("Int64", e).unwrap_err();
        assert!(matches!(error, EvalError::Operands { .. }), "{e}: {error}");
    }
    let unstated = value("Int64", "@prim(load_int64)(0)")
        .unwrap_err()
        .to_string();
    assert!(
        unstated.contains("`load_int64`") && unstated.contains("memory"),
        "{unstated}"
    );
    let unknown = value("Int64", "@prim(no_such)(0)").unwrap_err().to_string();
    assert!(
        unknown.contains("`no_such`") && unknown.contains("not list"),
        "{unknown}"
    );
}

#[test]
fn a_failed_comparison_shows_its_sides() {
    let text = "test t = @prim(eq_int)(1, 2)\n";
    let (items, _) = parse_text(&EmptyEnv, "", text, Default::default()).unwrap();
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    let outcome = run_test(&Records::new(&records), &records[0].id, Limits::default()).unwrap();
    let sides = Some(("1".to_string(), "2".to_string()));
    assert_eq!(outcome, Outcome::Failed { sides });
}

/// Kept test results are keyed by `VERSION`: when this fails, the table
/// means something else now, so raise `VERSION` and write both here.
#[test]
fn a_changed_meaning_needs_a_new_version() {
    let ints = [0, 1, 2, u64::MAX, 1 << 63, (1 << 63) - 1].map(|x| PrimValue::int(64, x));
    let floats = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        2.0,
        0.1,
        1e300,
        f64::INFINITY,
        f64::NAN,
    ]
    .map(PrimValue::Float64);
    let mut text = String::new();
    for p in PRIMS {
        text += &format!(
            "{} {:?} {:?} {}\n",
            p.name, p.arguments, p.result, p.meaning
        );
        let operands: &[PrimValue] = match p.arguments[0] {
            PrimType::Int => &ints,
            _ => &floats,
        };
        for a in operands {
            let seconds = if p.arguments.len() == 2 {
                operands
            } else {
                &operands[..1]
            };
            for b in seconds {
                let given = [*a, *b];
                let result = apply(p.name, &given[..p.arguments.len()]).unwrap();
                text += &match result {
                    PrimValue::Float64(x) => format!("{:x};", x.to_bits()),
                    other => format!("{other:?};"),
                };
            }
        }
    }
    let digest = text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    assert_eq!(
        (VERSION, digest),
        ("11", 0x5af6_2588_72de_294a),
        "{digest:#x}"
    );
}
