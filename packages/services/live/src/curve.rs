//! One value of a run over its steps, to be plotted: a number of the whole
//! run by its name, a block's as `block.field`, as a record names them, or a
//! message's as `sender>receiver.field`.

use crate::{Live, Past};

/// The points of one value, in step order. Only the steps that said something
/// about it: between them it holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    pub points: Vec<(u64, f64)>,
}

impl Live {
    /// The names of the values it has, those of the whole run first.
    pub fn curve_names(&self) -> Vec<String> {
        let now = self.now();
        let blocks = now
            .nodes
            .iter()
            .chain(&now.edges)
            .flat_map(|(id, fields)| fields.keys().map(move |field| format!("{id}.{field}")));
        now.scalars.keys().cloned().chain(blocks).collect()
    }

    /// The value named over the steps that can still be gone back to.
    pub fn curve(&self, name: &str) -> Curve {
        let block = name.rsplit_once('.');
        let points = self.steps().filter_map(|step| {
            let value = step.scalars.get(name).or_else(|| {
                let (id, field) = block?;
                step.nodes
                    .get(id)
                    .or_else(|| step.edges.get(id))?
                    .get(field)
            })?;
            Some((step.n, value.0))
        });
        Curve {
            points: points.collect(),
        }
    }
}

impl Past {
    /// The names of the values that were recorded.
    pub fn curve_names(&self) -> Vec<String> {
        self.series.keys().cloned().collect()
    }

    /// The value named over its steps: a long series has one point for each
    /// stretch, at its last step (ADR-0034). A value that was no number is
    /// there where it began.
    pub fn curve(&self, name: &str) -> Curve {
        let Some(series) = self.series.get(name) else {
            return Curve::default();
        };
        let mut points: Vec<(u64, f64)> = series
            .buckets
            .iter()
            .map(|bucket| (bucket.last, bucket.value))
            .collect();
        if let Some(bad) = series.first_bad {
            let at = points.partition_point(|p| p.0 < bad);
            points.insert(at, (bad, f64::NAN));
        }
        Curve { points }
    }
}

#[cfg(test)]
mod tests {
    use crate::{LiveRuns, RunKey};
    use moonkale_state::runs::{Run, RunId, Series};

    #[test]
    fn a_curve_has_the_steps_that_said_the_value() {
        let runs = LiveRuns::default();
        let mut tap = runs.tap();
        tap.feed(b"{\"moonkale\":\"start\",\"v\":1,\"kind\":\"example\"}\n");
        tap.feed(b"{\"moonkale\":\"step\",\"n\":1,\"scalars\":{\"loss\":3},\"nodes\":{\"x\":{\"mean\":1}}}\n");
        tap.feed(b"{\"moonkale\":\"step\",\"n\":4,\"scalars\":{\"loss\":2}}\n");
        let id = runs.list()[0].id;
        runs.with(id, |live| {
            assert_eq!(live.curve_names(), ["loss", "x.mean"]);
            assert_eq!(live.curve("loss").points, [(1, 3.0), (4, 2.0)]);
            assert_eq!(live.curve("x.mean").points, [(1, 1.0)]);
            assert!(live.curve("x.var").points.is_empty());
        });
    }

    #[test]
    fn a_record_has_its_bad_value_where_it_began() {
        let mut series = Series::default();
        [(1, 1.0), (2, f64::NAN), (3, 2.0)]
            .iter()
            .for_each(|(n, v)| series.push(*n, *v));
        let past = crate::Past {
            run: Run::new(RunId::new(1, 1), "example", "chain", "w"),
            title: "chain".into(),
            series: [("loss".to_string(), series)].into(),
        };
        let points = past.curve("loss").points;
        assert_eq!(points.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(points[1].1.is_nan());
        assert_eq!(past.curve_names(), ["loss"]);
    }

    #[test]
    fn a_cursor_is_per_run_and_following_forgets_it() {
        let runs = LiveRuns::default();
        let (a, b) = (RunKey::Live(1), RunKey::Past(RunId::new(1, 0)));
        let before = runs.version();
        runs.set_cursor(a, Some(3));
        assert_eq!((runs.cursor(a), runs.cursor(b)), (Some(3), None));
        assert!(runs.version() > before);
        let version = runs.version();
        runs.set_cursor(a, Some(3));
        assert_eq!(runs.version(), version);
        runs.set_cursor(a, None);
        assert_eq!(runs.cursor(a), None);
        for id in 0..40 {
            runs.set_cursor(RunKey::Live(id), Some(1));
        }
        assert_eq!(runs.cursor(RunKey::Live(0)), None);
        assert_eq!(runs.cursor(RunKey::Live(39)), Some(1));
    }
}
