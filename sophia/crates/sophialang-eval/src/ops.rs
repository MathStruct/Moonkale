//! The built-in operators on machine values. Their meaning is Julia's for
//! two operands of one type; `sophialang_eval.md` states it.

use std::cmp::Ordering;

use crate::machine::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    pub const ALL: [Op; 10] = [
        Op::Add,
        Op::Sub,
        Op::Mul,
        Op::Div,
        Op::Eq,
        Op::Ne,
        Op::Lt,
        Op::Le,
        Op::Gt,
        Op::Ge,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Div => "/",
            Op::Eq => "==",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
        }
    }

    /// `+ - * /`. `None` when the operands are not numbers of one type.
    pub fn arithmetic(self, a: Value, b: Value) -> Option<Value> {
        Some(match (a, b) {
            (Value::Int64(a), Value::Int64(b)) => match self {
                Op::Add => Value::Int64(a.wrapping_add(b)),
                Op::Sub => Value::Int64(a.wrapping_sub(b)),
                Op::Mul => Value::Int64(a.wrapping_mul(b)),
                Op::Div => float(a as f64 / b as f64),
                _ => return None,
            },
            (Value::UInt64(a), Value::UInt64(b)) => match self {
                Op::Add => Value::UInt64(a.wrapping_add(b)),
                Op::Sub => Value::UInt64(a.wrapping_sub(b)),
                Op::Mul => Value::UInt64(a.wrapping_mul(b)),
                Op::Div => float(a as f64 / b as f64),
                _ => return None,
            },
            (Value::Float64(a), Value::Float64(b)) => {
                let (a, b) = (f64::from_bits(a), f64::from_bits(b));
                match self {
                    Op::Add => float(a + b),
                    Op::Sub => float(a - b),
                    Op::Mul => float(a * b),
                    Op::Div => float(a / b),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// What a comparison says of an ordering; `None` is an unordered pair,
    /// one with a NaN.
    pub fn holds(self, o: Option<Ordering>) -> bool {
        match self {
            Op::Eq => o == Some(Ordering::Equal),
            Op::Ne => o != Some(Ordering::Equal),
            Op::Lt => o == Some(Ordering::Less),
            Op::Le => matches!(o, Some(Ordering::Less | Ordering::Equal)),
            Op::Gt => o == Some(Ordering::Greater),
            Op::Ge => matches!(o, Some(Ordering::Greater | Ordering::Equal)),
            _ => false,
        }
    }
}

fn float(x: f64) -> Value {
    Value::Float64(x.to_bits())
}
