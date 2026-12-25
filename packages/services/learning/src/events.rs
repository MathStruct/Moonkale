//! The history: a list of events that is only added to, and its file (§6).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// The largest file of events that is read.
pub const MAX_FILE: usize = 64 * 1024 * 1024;
const HEADER: &str = r#"{"format":"mathstruct-events","version":1}"#;

/// One event. Fields this program does not know stay in `more` and are written again (§6.7).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// The learner's time with its offset from UTC.
    pub at: String,
    pub device: String,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// What a learner can say to a card (§6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Again,
    Hard,
    Good,
    Easy,
    UnknownHidden,
    NotNow,
}

impl Answer {
    pub const GRADES: [Answer; 4] = [Self::Again, Self::Hard, Self::Good, Self::Easy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::Hard => "hard",
            Self::Good => "good",
            Self::Easy => "easy",
            Self::UnknownHidden => "unknown-hidden",
            Self::NotNow => "not-now",
        }
    }
    /// Whether the back was shown (§6.3).
    pub fn revealed(self) -> bool {
        !matches!(self, Self::UnknownHidden | Self::NotNow)
    }
}

impl Event {
    fn text(&self, field: &str) -> Option<&str> {
        self.more.get(field)?.as_str()
    }
    pub fn item(&self) -> Option<&str> {
        self.text("item")
    }
    pub fn answer(&self) -> Option<&str> {
        self.text("answer")
    }
    pub fn hash(&self) -> Option<&str> {
        self.text("hash")
    }

    /// An answer to an item; `hints` opened and `ms` in view.
    #[allow(clippy::too_many_arguments)]
    pub fn answered(
        id: String,
        at: String,
        device: String,
        item: &str,
        hash: &str,
        answer: Answer,
        hints: usize,
        ms: u64,
    ) -> Self {
        let mut more = Map::new();
        more.insert("item".into(), item.into());
        more.insert("hash".into(), hash.into());
        more.insert("answer".into(), answer.name().into());
        more.insert("revealed".into(), answer.revealed().into());
        more.insert("hints".into(), hints.into());
        more.insert("ms".into(), ms.into());
        Self {
            id,
            kind: "answer".into(),
            at,
            device,
            more,
        }
    }

    /// Takes the answer `event` back.
    pub fn undo(id: String, at: String, device: String, event: &str) -> Self {
        let mut more = Map::new();
        more.insert("event".into(), event.into());
        Self {
            id,
            kind: "undo".into(),
            at,
            device,
            more,
        }
    }

    fn check(&self) -> Result<(), &'static str> {
        if self.id.is_empty() || self.kind.is_empty() {
            return Err("no `id` or `type`");
        }
        if Moment::read(&self.at).is_none() {
            return Err("`at` is no time with an offset");
        }
        match self.kind.as_str() {
            "answer" if self.item().is_none() || self.answer().is_none() => {
                Err("an answer without `item` or `answer`")
            }
            "undo" if self.text("event").is_none() => Err("an undo without `event`"),
            _ => Ok(()),
        }
    }
}

/// `at`, read: milliseconds since 1970 in UTC, and as the learner's clock showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    pub utc: i64,
    pub wall: i64,
}

/// Days since 1970 of a date of the Gregorian calendar.
fn days_of(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date of a day since 1970: year, month, day.
pub fn date_of(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, doy - (153 * mp + 2) / 5 + 1)
}

impl Moment {
    /// `2026-12-23T16:04:11.123+01:00`, or with `Z`.
    pub fn read(at: &str) -> Option<Self> {
        let b = at.as_bytes();
        if !at.is_ascii() || b.len() < 20 {
            return None;
        }
        let number = |from: usize, to: usize| -> Option<i64> {
            let part = at.get(from..to)?;
            part.bytes().all(|c| c.is_ascii_digit()).then_some(())?;
            part.parse().ok()
        };
        let marks = [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')];
        if marks.iter().any(|&(i, c)| b[i] != c) {
            return None;
        }
        let (y, mo, d) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
        let (h, mi, s) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
        let day = days_of(y, mo, d);
        if date_of(day) != (y, mo, d) || h > 23 || mi > 59 || s > 59 {
            return None;
        }
        let mut rest = &at[19..];
        let mut ms = 0;
        if let Some(fraction) = rest.strip_prefix('.') {
            let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 9 {
                return None;
            }
            ms = format!("{:0<3}", &fraction[..digits])[..3].parse().ok()?;
            rest = &fraction[digits..];
        }
        let offset = if rest == "Z" {
            0
        } else {
            let o = rest.as_bytes();
            if o.len() != 6 || o[3] != b':' || !matches!(o[0], b'+' | b'-') {
                return None;
            }
            let from = at.len() - 6;
            let (oh, om) = (number(from + 1, from + 3)?, number(from + 4, from + 6)?);
            if oh > 23 || om > 59 {
                return None;
            }
            (oh * 60 + om) * if o[0] == b'-' { -1 } else { 1 }
        };
        let wall = (((day * 24 + h) * 60 + mi) * 60 + s) * 1000 + ms;
        Some(Self {
            utc: wall - offset * 60_000,
            wall,
        })
    }
}

/// The time as it is written in an event: `utc` in milliseconds, `offset` in minutes.
pub fn stamp(utc: i64, offset: i32) -> String {
    let wall = utc + i64::from(offset) * 60_000;
    let (y, m, d) = date_of(wall.div_euclid(86_400_000));
    let t = wall.rem_euclid(86_400_000);
    let sign = if offset < 0 { '-' } else { '+' };
    let o = offset.abs();
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}{sign}{:02}:{:02}",
        t / 3_600_000,
        t / 60_000 % 60,
        t / 1000 % 60,
        t % 1000,
        o / 60,
        o % 60
    )
}

/// What a file held: its events, and the lines that could not be read.
#[derive(Debug, Default, PartialEq)]
pub struct File {
    pub events: Vec<Event>,
    pub bad: Vec<String>,
}

/// Reads a file of events; an error if it is none, or of a version this program does not know.
pub fn read(text: &str) -> Result<File, String> {
    if text.len() > MAX_FILE {
        return Err("the file is too large".into());
    }
    let mut lines = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .lines()
        .enumerate();
    let header: Value = lines
        .next()
        .and_then(|(_, line)| serde_json::from_str(line).ok())
        .unwrap_or_default();
    if header["format"] != "mathstruct-events" {
        return Err("this is not a file of learning events".into());
    }
    if header["version"] != 1 {
        return Err(format!("the file has version {}", header["version"]));
    }
    let mut file = File::default();
    for (i, line) in lines.filter(|(_, line)| !line.trim().is_empty()) {
        let event = serde_json::from_str::<Event>(line)
            .map_err(|e| e.to_string())
            .and_then(|e| e.check().map(|()| e).map_err(str::to_string));
        match event {
            Ok(event) => file.events.push(event),
            Err(why) => file.bad.push(format!("line {}: {why}", i + 1)),
        }
    }
    Ok(file)
}

/// The history as a file.
pub fn write(events: &[Event]) -> String {
    let mut text = format!("{HEADER}\n");
    for event in events {
        text += &serde_json::to_string(event).expect("events serialize");
        text.push('\n');
    }
    text
}

/// What uniting two histories gave (§6.5).
#[derive(Debug, Default, PartialEq)]
pub struct United {
    /// Not known before.
    pub added: Vec<Event>,
    /// Known already, and the same.
    pub known: usize,
    /// Known already and different: the one that was there stays.
    pub differing: usize,
}

/// What `new` adds to `have`.
pub fn unite(have: &[Event], new: Vec<Event>) -> United {
    let mut by_id: BTreeMap<String, Event> =
        have.iter().map(|e| (e.id.clone(), e.clone())).collect();
    let mut out = United::default();
    for event in new {
        match by_id.get(&event.id) {
            Some(there) if *there == event => out.known += 1,
            Some(_) => out.differing += 1,
            None => {
                by_id.insert(event.id.clone(), event.clone());
                out.added.push(event);
            }
        }
    }
    out
}

/// The answers that count, in order: those not taken back (§6.4, §6.6).
pub fn answers(events: &[Event]) -> Vec<(&Event, Moment)> {
    let undone: HashSet<&str> = events
        .iter()
        .filter(|e| e.kind == "undo")
        .filter_map(|e| e.text("event"))
        .collect();
    let mut answers: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "answer" && !undone.contains(e.id.as_str()))
        .filter_map(|e| Some((e, Moment::read(&e.at)?)))
        .collect();
    answers.sort_by(|(a, x), (b, y)| x.utc.cmp(&y.utc).then_with(|| a.id.cmp(&b.id)));
    answers
}
