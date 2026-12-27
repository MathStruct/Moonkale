//! A run's values over its steps (WP-40, LT-12): one value as a line, and a
//! cursor at the step the run is gone back to. The cursor is the run's own,
//! shared through `LiveRuns`, so the flow's slider and this plot move each
//! other. Nothing here changes a document or a record.

use crate::L;
use dioxus::prelude::*;
use moonkale_ext_api::{t, Workspace};
use moonkale_live::{Curve, LiveRuns, Number, RunKey, Slot};
use std::time::Duration;

const CSS: Asset = asset!("/assets/plot.css");
/// The least time between two drawings of a run.
const EVERY: Duration = Duration::from_millis(100);
/// Room for the labels around the plotting area.
const LEFT: f64 = 64.0;
const RIGHT: f64 = 16.0;
const TOP: f64 = 12.0;
const BOTTOM: f64 = 28.0;

/// A run that can be plotted.
#[derive(Clone, PartialEq)]
struct Choice {
    key: RunKey,
    name: String,
}

/// The runs, the record the Runs panel put on the flows first.
fn runs_to_plot(runs: &LiveRuns) -> Vec<Choice> {
    let past = |slot| {
        runs.past(slot).map(|(_, past)| Choice {
            key: RunKey::Past(past.run.id),
            name: past.title.clone(),
        })
    };
    let live = runs.list().into_iter().map(|run| Choice {
        key: RunKey::Live(run.id),
        name: format!("{} #{}", run.title, run.id),
    });
    past(Slot::Shown)
        .into_iter()
        .chain(live)
        .chain(past(Slot::Compared))
        .collect()
}

/// The names of a run's values, and its first and last step.
fn values_of(runs: &LiveRuns, key: RunKey) -> Option<(Vec<String>, u64, u64)> {
    match key {
        RunKey::Live(id) => runs.with(id, |live| {
            Some((live.curve_names(), live.first_step()?, live.last_step()?))
        })?,
        RunKey::Past(id) => [Slot::Shown, Slot::Compared].iter().find_map(|slot| {
            let (_, past) = runs.past(*slot).filter(|(_, p)| p.run.id == id)?;
            let (first, last) = past.steps()?;
            Some((past.curve_names(), first, last))
        }),
    }
}

fn curve_of(runs: &LiveRuns, key: RunKey, name: &str) -> Curve {
    match key {
        RunKey::Live(id) => runs.with(id, |live| live.curve(name)).unwrap_or_default(),
        RunKey::Past(id) => [Slot::Shown, Slot::Compared]
            .iter()
            .find_map(|slot| {
                let (_, past) = runs.past(*slot).filter(|(_, p)| p.run.id == id)?;
                Some(past.curve(name))
            })
            .unwrap_or_default(),
    }
}

/// Where steps and values are in the drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    first: u64,
    last: u64,
    low: f64,
    high: f64,
    width: f64,
    height: f64,
}

impl Frame {
    fn new(first: u64, last: u64, curve: &Curve, width: f64, height: f64) -> Self {
        let finite = curve.points.iter().map(|p| p.1).filter(|v| v.is_finite());
        let (mut low, mut high) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |a, v| {
            (a.0.min(v), a.1.max(v))
        });
        if low > high {
            (low, high) = (0.0, 1.0);
        } else if low == high {
            // A margin of the value's own size: ±1 is lost on 1e300.
            let margin = Some(low.abs() * 0.1)
                .filter(|m| *m >= f64::MIN_POSITIVE)
                .unwrap_or(1.0);
            (low, high) = (
                (low - margin).max(f64::MIN),
                (high + margin).min(f64::MAX),
            );
        }
        Self {
            first,
            last,
            low,
            high,
            width: width.max(LEFT + RIGHT + 10.0),
            height: height.max(TOP + BOTTOM + 10.0),
        }
    }

    fn inner(&self) -> (f64, f64) {
        (self.width - LEFT - RIGHT, self.height - TOP - BOTTOM)
    }

    fn x(&self, step: u64) -> f64 {
        if self.last <= self.first {
            return LEFT + self.inner().0 / 2.0;
        }
        LEFT + step.saturating_sub(self.first) as f64 / (self.last - self.first) as f64
            * self.inner().0
    }

    fn y(&self, value: f64) -> f64 {
        // Halves, because `high - low` overflows from -1e308 to 1e308.
        let span = self.high / 2.0 - self.low / 2.0;
        let part = if span > 0.0 {
            (value / 2.0 - self.low / 2.0) / span
        } else {
            0.5
        };
        TOP + (1.0 - part) * self.inner().1
    }

    /// The step nearest to a position across the drawing.
    fn step_at(&self, x: f64) -> u64 {
        let part = ((x - LEFT) / self.inner().0).clamp(0.0, 1.0);
        self.first + (part * self.last.saturating_sub(self.first) as f64).round() as u64
    }

    /// The line through the values; broken where one is no number.
    fn path(&self, curve: &Curve) -> String {
        let mut path = String::new();
        let mut drawing = false;
        for (step, value) in &curve.points {
            if !value.is_finite() {
                drawing = false;
                continue;
            }
            let command = if drawing { 'L' } else { 'M' };
            path.push_str(&format!(
                "{command}{:.1} {:.1}",
                self.x(*step),
                self.y(*value)
            ));
            drawing = true;
        }
        path
    }
}

/// The value that holds at a step: of the last point at or before it.
fn value_at(curve: &Curve, step: u64) -> Option<f64> {
    let after = curve.points.partition_point(|p| p.0 <= step);
    Some(curve.points.get(after.checked_sub(1)?)?.1)
}

/// The end of a run is the run followed again, as on the flow's slider.
fn gone_back(step: u64, last: u64) -> Option<u64> {
    (step < last).then_some(step)
}

#[component]
pub(crate) fn RunPlot(ws: Workspace) -> Element {
    let runs = use_hook(|| ws.shared_state(LiveRuns::default));
    let mut version = use_signal(|| 0);
    let watched = runs.clone();
    moonkale_ext_api::crash::use_future(move || {
        let runs = watched.clone();
        async move {
            loop {
                let seen = *version.peek();
                let next = runs.changed(seen).await;
                version.set(next);
                futures_timer::Delay::new(EVERY).await;
            }
        }
    });
    let mut wanted = use_signal(|| None::<RunKey>);
    let mut named = use_signal(|| None::<String>);
    let mut size = use_signal(|| (640.0_f64, 320.0_f64));
    let mut dragging = use_signal(|| false);
    let _ = version();

    let all = runs_to_plot(&runs);
    let chosen = wanted()
        .and_then(|key| all.iter().find(|c| c.key == key))
        .or_else(|| all.first())
        .cloned();
    let values = chosen
        .as_ref()
        .and_then(|c| Some((c.key, values_of(&runs, c.key)?)));
    let Some((key, (names, first, last))) = values else {
        return rsx! {
            moonkale_ext_api::Stylesheet { href: CSS }
            div { class: "mk-plot mk-run-plot",
                p { class: "mk-plot-help", {t!(ws, L, "plot-run-none")} }
            }
        };
    };
    let name = named()
        .filter(|n| names.contains(n))
        .or_else(|| names.first().cloned())
        .unwrap_or_default();
    let curve = curve_of(&runs, key, &name);
    let (width, height) = size();
    let frame = Frame::new(first, last, &curve, width, height);
    let at = runs.cursor(key);
    let step = at.map_or(last, |n| n.clamp(first, last));
    let value = value_at(&curve, step).map(|v| Number(v).short());
    let x = frame.x(step);
    let (inner_width, inner_height) = frame.inner();
    let (for_down, for_move, for_key, for_follow) =
        (runs.clone(), runs.clone(), runs.clone(), runs.clone());
    let go = move |runs: &LiveRuns, x: f64| {
        runs.set_cursor(key, gone_back(frame.step_at(x), last));
    };
    rsx! {
        moonkale_ext_api::Stylesheet { href: CSS }
        div { class: "mk-plot mk-run-plot", "data-step": "{step}", "data-follows": "{at.is_none()}",
            div { class: "mk-plot-toolbar",
                label { {t!(ws, L, "plot-run-run")}
                    select { class: "mk-run-plot-run",
                        onchange: moonkale_ext_api::crash::event({
                            let all = all.clone();
                            move |e: FormEvent| {
                                wanted.set(e.value().parse::<usize>().ok().and_then(|i| all.get(i)).map(|c| c.key));
                            }
                        }),
                        for (i, c) in all.iter().enumerate() {
                            option { key: "{i}", value: "{i}", selected: c.key == key, "{c.name}" }
                        }
                    }
                }
                label { {t!(ws, L, "plot-run-value")}
                    select { class: "mk-run-plot-value",
                        onchange: moonkale_ext_api::crash::event(move |e: FormEvent| named.set(Some(e.value()))),
                        for n in names.iter() {
                            option { key: "{n}", value: "{n}", selected: *n == name, "{n}" }
                        }
                    }
                }
                span { class: "mk-run-plot-at",
                    {t!(ws, L, "plot-run-step", step = step.to_string(), last = last.to_string())}
                    if let Some(value) = &value { " · {name} {value}" }
                }
                if at.is_some() {
                    button { class: "mk-btn mk-run-plot-follow",
                        onclick: moonkale_ext_api::crash::event(move |_| for_follow.set_cursor(key, None)),
                        {t!(ws, L, "plot-run-follow")}
                    }
                }
            }
            p { class: "mk-plot-help", {t!(ws, L, "plot-run-help")} }
            svg {
                class: "mk-plot-canvas mk-run-plot-canvas",
                view_box: "0 0 {frame.width} {frame.height}",
                tabindex: "0",
                role: "slider",
                "aria-label": t!(ws, L, "plot-run-cursor"),
                "aria-valuemin": "{first}",
                "aria-valuemax": "{last}",
                "aria-valuenow": "{step}",
                onresize: move |e| {
                    if let Ok(z) = e.get_content_box_size() {
                        size.set((z.width.max(1.0), z.height.max(1.0)));
                    }
                },
                onpointerdown: move |e: PointerEvent| {
                    if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                        dragging.set(true);
                        go(&for_down, e.element_coordinates().x);
                    }
                },
                onpointermove: move |e: PointerEvent| {
                    if dragging() {
                        go(&for_move, e.element_coordinates().x);
                    }
                },
                onpointerup: move |_| dragging.set(false),
                onpointerleave: move |_| dragging.set(false),
                onkeydown: move |e: KeyboardEvent| {
                    let to = match e.key() {
                        Key::ArrowLeft => step.saturating_sub(1).max(first),
                        Key::ArrowRight => (step + 1).min(last),
                        Key::Home => first,
                        Key::End => last,
                        _ => return,
                    };
                    e.prevent_default();
                    e.stop_propagation();
                    for_key.set_cursor(key, gone_back(to, last));
                },
                line { class: "mk-plot-axis", x1: "{LEFT}", y1: "{TOP + inner_height}", x2: "{LEFT + inner_width}", y2: "{TOP + inner_height}" }
                line { class: "mk-plot-axis", x1: "{LEFT}", y1: "{TOP}", x2: "{LEFT}", y2: "{TOP + inner_height}" }
                for (i, v) in [frame.high, frame.low / 2.0 + frame.high / 2.0, frame.low].into_iter().enumerate() {
                    text { key: "y{i}", class: "mk-plot-tick", "text-anchor": "end", x: "{LEFT - 6.0}", y: "{frame.y(v) + 4.0}", "{Number(v).short()}" }
                }
                text { class: "mk-plot-tick", x: "{LEFT}", y: "{frame.height - 8.0}", "{first}" }
                text { class: "mk-plot-tick", "text-anchor": "end", x: "{LEFT + inner_width}", y: "{frame.height - 8.0}", "{last}" }
                path { class: "mk-plot-line", d: "{frame.path(&curve)}" }
                line { class: "mk-run-plot-cursor", x1: "{x}", y1: "{TOP}", x2: "{x}", y2: "{TOP + inner_height}" }
                if let Some(v) = value_at(&curve, step).filter(|v| v.is_finite()) {
                    circle { class: "mk-plot-point", cx: "{x}", cy: "{frame.y(v)}", r: "4" }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(points: &[(u64, f64)]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    #[test]
    fn steps_and_positions_go_both_ways() {
        let c = curve(&[(2, 1.0), (12, 3.0)]);
        let f = Frame::new(2, 12, &c, 640.0, 320.0);
        for step in 2..=12 {
            assert_eq!(f.step_at(f.x(step)), step);
        }
        assert_eq!(f.step_at(-100.0), 2);
        assert_eq!(f.step_at(1e6), 12);
        assert_eq!((f.y(3.0), f.y(1.0)), (TOP, 320.0 - BOTTOM));
    }

    #[test]
    fn one_step_and_one_value_still_draw() {
        let c = curve(&[(4, 2.0)]);
        let f = Frame::new(4, 4, &c, 640.0, 320.0);
        assert_eq!(f.step_at(0.0), 4);
        assert!(f.x(4).is_finite() && f.y(2.0).is_finite());
        assert!(f.path(&c).starts_with('M'));
    }

    #[test]
    fn a_line_breaks_where_a_value_is_no_number() {
        let c = curve(&[(1, 1.0), (2, f64::NAN), (3, 2.0), (4, 3.0)]);
        let f = Frame::new(1, 4, &c, 640.0, 320.0);
        assert_eq!(f.path(&c).matches('M').count(), 2);
        assert_eq!(value_at(&c, 0), None);
        assert!(value_at(&c, 2).unwrap().is_nan());
        assert_eq!(value_at(&c, 9), Some(3.0));
    }

    #[test]
    fn huge_and_constant_values_get_numbers_for_places() {
        for values in [
            vec![1e300, 1e300],
            vec![-1e308, 1e308],
            vec![f64::MAX],
            vec![f64::MIN],
            vec![5e-324],
            vec![0.0],
        ] {
            let points: Vec<_> = (1..).zip(values.iter().copied()).collect();
            let c = curve(&points);
            let f = Frame::new(1, points.len() as u64, &c, 640.0, 320.0);
            for v in values.iter().copied().chain([f.low, f.high]) {
                let y = f.y(v);
                assert!((TOP..=320.0 - BOTTOM).contains(&y), "{values:?}: {y}");
            }
        }
    }

    #[test]
    fn the_end_is_followed() {
        assert_eq!(gone_back(3, 5), Some(3));
        assert_eq!(gone_back(5, 5), None);
    }
}
