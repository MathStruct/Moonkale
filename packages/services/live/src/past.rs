//! A run that was recorded, read back to be shown where a live one is shown
//! (LT-13): the head and the series, as the store has them.

use crate::{Number, Step, Values};
use moonkale_state::runs::{Run, Series};
use std::collections::BTreeMap;

/// A recorded run. A series with more than 1024 values has one for each
/// stretch of them (ADR-0034), and messages on edges were never recorded.
pub struct Past {
    pub run: Run,
    /// What a list calls it, in the words of whoever read it.
    pub title: String,
    pub series: BTreeMap<String, Series>,
}

/// The value at step `n`, `None` before the series has one.
fn value_at(series: &Series, n: u64) -> Option<f64> {
    let after = series.buckets.partition_point(|bucket| bucket.first <= n);
    let number = after.checked_sub(1).map(|i| &series.buckets[i]);
    match series.first_bad {
        // No number since its last one: that is what it came to.
        Some(bad) if bad <= n && number.is_none_or(|b| b.last < bad) => Some(f64::NAN),
        _ => number.map(|bucket| bucket.value),
    }
}

impl Past {
    /// The first and the last step it has a value for.
    pub fn steps(&self) -> Option<(u64, u64)> {
        let ends = self.series.values().filter_map(|series| {
            let first = series.buckets.first().map(|b| b.first);
            let last = series.buckets.last().map(|b| b.last);
            let first = first.into_iter().chain(series.first_bad).min()?;
            Some((first, last.into_iter().chain(series.first_bad).max()?))
        });
        ends.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Whether it has a number of a block that `is_block` knows.
    pub fn has_block(&self, is_block: impl Fn(&str) -> bool) -> bool {
        self.series
            .keys()
            .any(|name| name.rsplit_once('.').is_some_and(|(id, _)| is_block(id)))
    }

    /// The values at step `n`. A record names a block's number `block.field`,
    /// as a number of the whole run may be named too: `is_block` tells them
    /// apart.
    pub fn values_at(&self, n: u64, is_block: impl Fn(&str) -> bool) -> Values {
        let mut step = Step {
            n,
            ..Step::default()
        };
        for (name, series) in &self.series {
            let Some(value) = value_at(series, n).map(Number) else {
                continue;
            };
            match name.rsplit_once('.').filter(|(block, _)| is_block(block)) {
                Some((block, field)) => {
                    let fields = step.nodes.entry(block.into()).or_default();
                    fields.insert(field.into(), value);
                }
                None => {
                    step.scalars.insert(name.clone(), value);
                }
            }
        }
        let mut values = Values::default();
        values.apply(&step);
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_state::runs::RunId;

    fn series(values: &[(u64, f64)]) -> Series {
        let mut series = Series::default();
        values.iter().for_each(|(n, v)| series.push(*n, *v));
        series
    }

    #[test]
    fn a_record_gives_back_the_values_at_a_step() {
        let past = Past {
            run: Run::new(RunId::new(1, 1), "example", "chain", "w"),
            title: "chain".into(),
            series: [
                (
                    "x.mean".into(),
                    series(&[(2, 1.0), (3, 2.0), (5, f64::NAN)]),
                ),
                ("loss.train".into(), series(&[(1, 9.0), (4, 8.0)])),
            ]
            .into(),
        };
        assert_eq!(past.steps(), Some((1, 5)));
        assert!(past.has_block(|id| id == "x") && !past.has_block(|id| id == "mean"));
        let at = |n| past.values_at(n, |id| id == "x");
        assert!(at(1).nodes.is_empty());
        assert_eq!(at(1).scalars["loss.train"].0, 9.0);
        assert_eq!(at(4).nodes["x"]["mean"].0, 2.0);
        assert_eq!(at(4).scalars["loss.train"].0, 8.0);
        assert!(at(5).nodes["x"]["mean"].0.is_nan());
        assert_eq!(at(5).len(), 2);
    }
}
