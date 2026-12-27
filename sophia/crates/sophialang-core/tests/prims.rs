//! B-113: the meaning of each operation against real Julia, from the table
//! `julia-semantics/prim_oracle.tsv` that `prim_oracle.jl` wrote.

use std::collections::{BTreeMap, BTreeSet};

use sophialang_core::prims::{NAN_BITS, PRIMS, PrimType, PrimValue, UNSTATED, apply, prim};

const TABLE: &str = include_str!("julia-semantics/prim_oracle.tsv");

fn hex(s: &str) -> u64 {
    u64::from_str_radix(s, 16).unwrap()
}

/// The bits of a result, as `prim_oracle.jl` writes them.
fn bits(v: PrimValue) -> u64 {
    match v {
        PrimValue::Int { bits, .. } => bits,
        PrimValue::Float64(x) => x.to_bits(),
        PrimValue::Bool(b) => b.into(),
    }
}

/// How equal is equal: the same bits; any NaN is any NaN (except `neg_float`'s); `log_float` may
/// be one unit in the last place off, since libraries differ there.
fn agrees(name: &str, ours: PrimValue, julia: u64) -> bool {
    match ours {
        PrimValue::Float64(x) => {
            let y = f64::from_bits(julia);
            // A sign flip is defined on every bit pattern.
            if name != "neg_float" && (x.is_nan() || y.is_nan()) {
                x.is_nan() && y.is_nan()
            } else if name == "log_float" && x.is_finite() && y.is_finite() {
                x.to_bits().abs_diff(julia) <= 1
            } else {
                x.to_bits() == julia
            }
        }
        _ => bits(ours) == julia,
    }
}

fn lines(tag: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    TABLE
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(move |f| f[0] == tag)
}

#[test]
fn every_operation_of_the_table_is_compared_with_julia() {
    let rows: BTreeSet<&str> = lines("row").map(|f| f[1]).collect();
    let all8: BTreeSet<&str> = lines("all8").map(|f| f[1]).collect();
    let names: BTreeSet<&str> = PRIMS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), PRIMS.len(), "a name twice");
    assert_eq!(rows, names);
    let integer: BTreeSet<&str> = PRIMS
        .iter()
        .filter(|p| p.arguments[0] == PrimType::Int)
        .map(|p| p.name)
        .collect();
    assert_eq!(
        all8, integer,
        "every integer operation is exhaustive at 8 bits"
    );
}

#[test]
fn integer_operations_agree_on_all_8_bit_operands() {
    let mut digests = 0;
    for f in lines("all8") {
        let (name, a) = (f[1], PrimValue::int(8, hex(f[2])));
        let mut h = 0xcbf29ce484222325u64;
        let mut add = |v: PrimValue| h = (h ^ (bits(v) & 0xff)).wrapping_mul(0x100000001b3);
        if prim(name).unwrap().arguments.len() == 1 {
            add(apply(name, &[a]).unwrap());
        } else {
            for b in 0..=255 {
                add(apply(name, &[a, PrimValue::int(8, b)]).unwrap());
            }
        }
        assert_eq!(h, hex(f[3]), "{name} with first operand {}", f[2]);
        digests += 1;
    }
    let integer = PRIMS.iter().filter(|p| p.arguments[0] == PrimType::Int);
    assert_eq!(digests, 256 * integer.count());
}

#[test]
fn operations_agree_on_special_and_random_operands() {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    for f in lines("row") {
        let p = prim(f[1]).unwrap();
        assert_eq!(f.len(), p.arguments.len() + 3, "{f:?}");
        let arguments: Vec<PrimValue> = p
            .arguments
            .iter()
            .zip(&f[2..])
            .map(|(t, s)| match t {
                PrimType::Int => PrimValue::int(64, hex(s)),
                PrimType::Float64 => PrimValue::Float64(f64::from_bits(hex(s))),
                PrimType::Bool => PrimValue::Bool(hex(s) != 0),
            })
            .collect();
        let ours = apply(p.name, &arguments).unwrap();
        let of_type = matches!(
            (p.result, ours),
            (PrimType::Int, PrimValue::Int { .. })
                | (PrimType::Float64, PrimValue::Float64(_))
                | (PrimType::Bool, PrimValue::Bool(_))
        );
        assert!(of_type, "{}: {ours:?}", p.name);
        if !agrees(p.name, ours, hex(f[f.len() - 1])) {
            wrong.push(format!("{f:?} gives {ours:?}"));
        }
        *count.entry(p.name).or_default() += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} differ: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    assert!(count.values().all(|n| *n >= 100), "{count:?}");
}

/// Every `@prim` written in sophialang's own sources has a meaning, or says
/// why it has none yet.
#[test]
fn every_primitive_in_the_sources_is_listed() {
    let lang = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang");
    let mut seen = 0;
    let mut directories = vec![lang];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|e| e == "sph") {
                let text = std::fs::read_to_string(&path).unwrap();
                for after in text.split("@prim(").skip(1) {
                    let name = after.split(')').next().unwrap();
                    assert!(
                        prim(name).is_some() || UNSTATED.iter().any(|(n, _)| *n == name),
                        "{}: @prim({name})",
                        path.display()
                    );
                    seen += 1;
                }
            }
        }
    }
    assert!(seen > 0);
    assert!(UNSTATED.iter().all(|(n, _)| prim(n).is_none()));
}

#[test]
fn wrong_arguments_have_no_result() {
    let int = |w| PrimValue::int(w, 1);
    assert_eq!(apply("add_int", &[int(8), int(64)]), None);
    assert_eq!(apply("add_int", &[int(64)]), None);
    assert_eq!(apply("add_float", &[int(64), int(64)]), None);
    assert_eq!(apply("load_int64", &[int(64)]), None);
}

/// The bits are the meaning, not only closeness to Julia: the same on every
/// machine. A change of this digest changes what stored results mean.
#[test]
fn float_results_have_fixed_bits() {
    let mut h = 0xcbf29ce484222325u64;
    for f in lines("row") {
        let p = prim(f[1]).unwrap();
        if p.arguments[0] != PrimType::Float64 {
            continue;
        }
        let arguments: Vec<PrimValue> = f[2..f.len() - 1]
            .iter()
            .map(|s| PrimValue::Float64(f64::from_bits(hex(s))))
            .collect();
        for byte in bits(apply(p.name, &arguments).unwrap()).to_le_bytes() {
            h = (h ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    assert_eq!(h, 0x2787_687d_8b78_3bcc, "{h:#x}");
}

#[test]
fn arithmetic_gives_one_nan() {
    let x = |b| PrimValue::Float64(f64::from_bits(b));
    let odd = 0xfff0_0000_0000_0001;
    for (name, arguments) in [
        ("add_float", vec![x(odd), x(0)]),
        ("sqrt_float", vec![PrimValue::Float64(-1.0)]),
        ("log_float", vec![PrimValue::Float64(-1.0)]),
        ("div_float", vec![x(0), x(0)]),
    ] {
        assert_eq!(bits(apply(name, &arguments).unwrap()), NAN_BITS, "{name}");
    }
    assert_eq!(
        bits(apply("neg_float", &[x(odd)]).unwrap()),
        odd ^ (1 << 63)
    );
}
