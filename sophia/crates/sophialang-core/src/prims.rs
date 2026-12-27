//! The table of built-in operations, `Term::Prim` (SPEC-003 §3): what each
//! one takes, gives and means. [`apply`] is the meaning as Rust; it is
//! compared with real Julia. See `prims.md`.

/// The type of an operand or a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimType {
    /// A machine integer of 8, 16, 32 or 64 bits; all the integers of one
    /// operation have one width. Signed or not is the operation's choice.
    Int,
    Float64,
    Bool,
}

/// One operation of the table.
#[derive(Debug)]
pub struct Prim {
    pub name: &'static str,
    pub arguments: &'static [PrimType],
    pub result: PrimType,
    pub meaning: &'static str,
}

use PrimType::{Bool, Float64, Int};

macro_rules! table {
    ($($name:literal ($($a:ident),+) -> $r:ident: $meaning:literal;)*) => {
        &[$(Prim {
            name: $name,
            arguments: &[$($a),+],
            result: $r,
            meaning: $meaning,
        }),*]
    };
}

/// Every operation with a stated meaning. The names are Julia's intrinsics
/// where Julia has one.
pub const PRIMS: &[Prim] = table! {
    // The names are part of the ids of stored terms: stable from here.
    "add_int" (Int, Int) -> Int: "the sum modulo 2^width";
    "sub_int" (Int, Int) -> Int: "the difference modulo 2^width";
    "mul_int" (Int, Int) -> Int: "the product modulo 2^width";
    "neg_int" (Int) -> Int: "zero minus the operand, modulo 2^width";
    "eq_int" (Int, Int) -> Bool: "the two bit patterns are the same";
    "ne_int" (Int, Int) -> Bool: "the two bit patterns differ";
    "slt_int" (Int, Int) -> Bool: "less than, both read as two's complement";
    "sle_int" (Int, Int) -> Bool: "at most, both read as two's complement";
    "ult_int" (Int, Int) -> Bool: "less than, both read as unsigned";
    "ule_int" (Int, Int) -> Bool: "at most, both read as unsigned";
    "add_float" (Float64, Float64) -> Float64: "IEEE 754 addition, to nearest, ties to even";
    "sub_float" (Float64, Float64) -> Float64: "IEEE 754 subtraction, to nearest, ties to even";
    "mul_float" (Float64, Float64) -> Float64: "IEEE 754 multiplication, to nearest, ties to even";
    "div_float" (Float64, Float64) -> Float64: "IEEE 754 division, to nearest, ties to even";
    "neg_float" (Float64) -> Float64: "the operand with its sign bit flipped, a NaN's too";
    "eq_float" (Float64, Float64) -> Bool: "IEEE 754 equality: a NaN equals nothing, 0.0 equals -0.0";
    "ne_float" (Float64, Float64) -> Bool: "not eq_float";
    "lt_float" (Float64, Float64) -> Bool: "IEEE 754 less than: false with a NaN";
    "le_float" (Float64, Float64) -> Bool: "IEEE 754 at most: false with a NaN";
    "sqrt_float" (Float64) -> Float64: "IEEE 754 square root, correctly rounded; NaN below -0.0, and -0.0 for -0.0";
    "log_float" (Float64) -> Float64: "the natural logarithm as fdlibm's algorithm computes it (the libm crate, 0.2); -inf for a zero of either sign, NaN below zero";
};

/// Operations that appear in sources and have no meaning here yet, with why.
pub const UNSTATED: &[(&str, &str)] = &[
    (
        "load_int64",
        "reads memory: there is no memory in the core (B-114)",
    ),
    ("launch", "starts a kernel on a device: no device model yet"),
];

/// The table's entry for `name`.
pub fn prim(name: &str) -> Option<&'static Prim> {
    PRIMS.iter().find(|p| p.name == name)
}

/// A value an operation takes or gives.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrimValue {
    /// The low `width` bits of `bits`; the others are zero.
    Int {
        width: u32,
        bits: u64,
    },
    Float64(f64),
    Bool(bool),
}

impl PrimValue {
    /// The integer of `width` bits with the low bits of `bits`.
    pub fn int(width: u32, bits: u64) -> PrimValue {
        PrimValue::Int {
            width,
            bits: bits & (u64::MAX >> (64 - width)),
        }
    }
}

/// The one NaN that arithmetic gives. Processors differ in the NaN they
/// make, and results are kept by content id.
pub const NAN_BITS: u64 = 0x7ff8_0000_0000_0000;

fn float(x: f64) -> PrimValue {
    // Chosen on the bits: written with `x.is_nan()`, an optimised build may
    // hand back `x`, any NaN being as good as another to the compiler.
    let bits = x.to_bits();
    let nan = bits << 1 > 0x7ff0_0000_0000_0000 << 1;
    PrimValue::Float64(f64::from_bits(if nan { NAN_BITS } else { bits }))
}

/// What the operation `name` gives for `arguments`. `None` when the table
/// has no such operation or the arguments are not of its types.
pub fn apply(name: &str, arguments: &[PrimValue]) -> Option<PrimValue> {
    use PrimValue as V;
    match *arguments {
        [V::Int { width, bits: a }, V::Int { width: w, bits: b }]
            if width == w && matches!(width, 8 | 16 | 32 | 64) =>
        {
            let signed = |x: u64| ((x << (64 - width)) as i64) >> (64 - width);
            Some(match name {
                "add_int" => V::int(width, a.wrapping_add(b)),
                "sub_int" => V::int(width, a.wrapping_sub(b)),
                "mul_int" => V::int(width, a.wrapping_mul(b)),
                "eq_int" => V::Bool(a == b),
                "ne_int" => V::Bool(a != b),
                "slt_int" => V::Bool(signed(a) < signed(b)),
                "sle_int" => V::Bool(signed(a) <= signed(b)),
                "ult_int" => V::Bool(a < b),
                "ule_int" => V::Bool(a <= b),
                _ => return None,
            })
        }
        [V::Int { width, bits }] if matches!(width, 8 | 16 | 32 | 64) => {
            (name == "neg_int").then(|| V::int(width, bits.wrapping_neg()))
        }
        [V::Float64(a), V::Float64(b)] => Some(match name {
            "add_float" => float(a + b),
            "sub_float" => float(a - b),
            "mul_float" => float(a * b),
            "div_float" => float(a / b),
            "eq_float" => V::Bool(a == b),
            "ne_float" => V::Bool(a != b),
            "lt_float" => V::Bool(a < b),
            "le_float" => V::Bool(a <= b),
            _ => return None,
        }),
        [V::Float64(a)] => Some(match name {
            "neg_float" => V::Float64(-a),
            "sqrt_float" => float(a.sqrt()),
            "log_float" => float(libm::log(a)),
            _ => return None,
        }),
        _ => None,
    }
}
