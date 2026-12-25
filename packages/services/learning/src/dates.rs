//! What follows from a history: when each item is due (§7). Nothing here is stored.

use crate::events::{answers, Answer, Event, Moment};
use std::collections::HashMap;

/// The name of what dates are computed with (§7.9).
pub const SCHEDULER: &str = "fsrs-6/default/0.9";

/// A calendar day of the learner, counted from 1970; it begins at 4 in the morning.
pub type Day = i64;

pub fn day_of(at: Moment) -> Day {
    (at.wall - 4 * 3_600_000).div_euclid(86_400_000)
}

/// The state of one item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemState {
    /// The day it is to be asked; none if there was only a "not now".
    pub due: Option<Day>,
    /// How many "don't know, keep it hidden" in a row; 0 if it is not open.
    pub open: u32,
    /// The day of the first of them.
    pub open_since: Option<Day>,
    /// The day of the last of them that counted.
    pub opened: Option<Day>,
    /// None before the first grade.
    pub memory: Option<Memory>,
    /// The day of the last grade that counted.
    pub graded: Option<Day>,
    /// The day of the first answer other than "not now".
    pub begun: Option<Day>,
    /// The last "not now": its day, and its place among all answers.
    pub deferred: Option<(Day, usize)>,
    /// Of the item as it was last graded.
    pub hash: Option<String>,
}

pub type States = HashMap<String, ItemState>;

/// FSRS-6 with its default parameters: stability in days, and difficulty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub stability: f64,
    pub difficulty: f64,
}

const W: [f64; 21] = [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
];

impl Memory {
    fn first(grade: u8) -> Self {
        Self {
            stability: W[usize::from(grade) - 1],
            difficulty: first_difficulty(grade).clamp(1.0, 10.0),
        }
    }

    /// After a grade given `days` after the last one; at least one day (§7.3).
    fn next(self, days: i64, grade: u8) -> Self {
        let (s, d, g) = (self.stability, self.difficulty, f64::from(grade));
        let factor = 0.9_f64.powf(-1.0 / W[20]) - 1.0;
        let r = (days as f64 / s * factor + 1.0).powf(-W[20]);
        let stability = if grade == 1 {
            let after =
                W[11] * d.powf(-W[12]) * ((s + 1.0).powf(W[13]) - 1.0) * ((1.0 - r) * W[14]).exp();
            after.min(s / (W[17] * W[18]).exp())
        } else {
            let hard = if grade == 2 { W[15] } else { 1.0 };
            let easy = if grade == 4 { W[16] } else { 1.0 };
            let growth = W[8].exp()
                * (11.0 - d)
                * s.powf(-W[9])
                * (((1.0 - r) * W[10]).exp() - 1.0)
                * hard
                * easy;
            s * (growth + 1.0)
        };
        let moved = d - (10.0 - d) / 9.0 * W[6] * (g - 3.0);
        Self {
            stability: stability.clamp(0.0001, 36_500.0),
            difficulty: (W[7] * first_difficulty(4) + (1.0 - W[7]) * moved).clamp(1.0, 10.0),
        }
    }

    /// Days until it is asked again (§7.4).
    pub fn interval(self) -> i64 {
        (self.stability.round() as i64).clamp(1, 3650)
    }
}

fn first_difficulty(grade: u8) -> f64 {
    W[4] - (W[5] * f64::from(grade - 1)).exp() + 1.0
}

fn grade_of(answer: &str) -> Option<u8> {
    Some(match answer {
        "again" | "unknown" => 1,
        "hard" => 2,
        "good" => 3,
        "easy" => 4,
        _ => return None,
    })
}

/// The pauses of an open item (§7.5).
const PAUSES: [i64; 6] = [1, 2, 4, 8, 16, 30];

/// The state of each item that was answered. `current` gives the id an item has today, for pages
/// that have moved.
pub fn states(events: &[Event], current: impl Fn(&str) -> String) -> States {
    let mut states = States::new();
    for (order, (event, at)) in answers(events).into_iter().enumerate() {
        let (Some(item), Some(answer)) = (event.item(), event.answer()) else {
            continue;
        };
        let grade = grade_of(answer);
        if grade.is_none() && !matches!(answer, "unknown-hidden" | "not-now") {
            continue;
        }
        let day = day_of(at);
        let state = states.entry(current(item)).or_default();
        if answer == "not-now" {
            state.deferred = Some((day, order));
            continue;
        }
        state.begun.get_or_insert(day);
        let Some(grade) = grade else {
            // several on a day are one, as with grades
            if state.open > 0 && state.opened.is_some_and(|last| day <= last) {
                continue;
            }
            if state.open == 0 {
                state.open_since = Some(day);
            }
            state.open += 1;
            state.opened = Some(day);
            let pause = PAUSES[(state.open as usize).min(PAUSES.len()) - 1];
            state.due = Some(day + pause);
            continue;
        };
        state.open = 0;
        state.hash = event.hash().map(str::to_string);
        // a day that is not after the last one, as after a flight to the west, is still that day
        let (memory, graded) = match (state.memory, state.graded) {
            (Some(memory), Some(last)) if day > last => (memory.next(day - last, grade), day),
            (Some(memory), Some(last)) => (memory, last),
            _ => (Memory::first(grade), day),
        };
        state.memory = Some(memory);
        state.graded = Some(graded);
        state.due = Some(graded + memory.interval());
    }
    states
}

/// The day an item would be due after each grade given at `at`.
pub fn due_after(
    events: &[Event],
    item: &str,
    at: &str,
    current: impl Fn(&str) -> String,
) -> [Day; 4] {
    let mut of_item: Vec<Event> = events
        .iter()
        .filter(|e| e.kind == "undo" || e.item().is_some_and(|i| current(i) == item))
        .cloned()
        .collect();
    Answer::GRADES.map(|grade| {
        // sorts after all others of the same moment
        let id = "\u{10ffff}".to_string();
        let at = at.to_string();
        of_item.push(Event::answered(
            id,
            at,
            String::new(),
            item,
            "",
            grade,
            0,
            0,
        ));
        let states = states(&of_item, &current);
        of_item.pop();
        states.get(item).and_then(|s| s.due).unwrap_or_default()
    })
}
