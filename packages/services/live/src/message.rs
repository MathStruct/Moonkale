//! One line of a run: a JSON object that begins with `{"moonkale":`, no space.

use moonkale_state::runs::Output;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

/// The version of the lines, in [`Start::v`]. A new field does not change it.
pub const VERSION: u32 = 1;

/// A number that may be none: JSON has no NaN and no infinity, so they are
/// `null` or a string (`"NaN"`, `"Inf"`), and arrive as NaN.
#[derive(Clone, Copy, Debug)]
pub struct Number(pub f64);

impl Number {
    /// In few characters: about four digits that say something.
    pub fn short(self) -> String {
        let n = self.0;
        if n.is_nan() {
            return "NaN".into();
        }
        if n == 0.0 {
            return "0".into();
        }
        let digits = n.abs().log10().floor();
        if !(-4.0..6.0).contains(&digits) {
            return format!("{n:.2e}");
        }
        format!("{n:.*}", (3.0 - digits).clamp(0.0, 6.0) as usize)
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0 || self.0.is_nan() && other.0.is_nan()
    }
}

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        if self.0.is_finite() {
            to.serialize_f64(self.0)
        } else {
            to.serialize_none()
        }
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Any {
            Number(f64),
            Text(String),
            None(()),
        }
        match Any::deserialize(from)? {
            Any::Number(n) => Ok(Self(n)),
            Any::None(()) => Ok(Self(f64::NAN)),
            Any::Text(t) if matches!(t.as_str(), "NaN" | "Inf" | "-Inf") => Ok(Self(f64::NAN)),
            Any::Text(t) => Err(serde::de::Error::custom(format!("{t:?} is no number"))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "moonkale", rename_all = "snake_case")]
pub enum Message {
    /// The first line, once.
    Start(Start),
    Step(Step),
    /// Something the run says; a line that is no message counts as one.
    Log {
        text: String,
    },
    /// A file it wrote.
    Output(Output),
    /// The last line. Without it the run is lost.
    End(Ending),
}

/// With what the run was started, as far as the program knows it. Which
/// document it came from is Moonkale's to say.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub v: u32,
    /// What runs: `rxinfer`, `lux`, `lenticulum`.
    pub kind: String,
    #[serde(default)]
    pub title: String,
    /// The content hash of the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub environment: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

/// What changed at a step: only that, not the whole state. Steps never go
/// back; several lines may have the same one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub n: u64,
    /// Of the whole run: a loss, the free energy.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scalars: BTreeMap<String, Number>,
    /// By the block's id in the flow: a belief's `mean` and `var`, a factor's `energy`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub nodes: BTreeMap<String, BTreeMap<String, Number>>,
    /// By `from>to`, both block ids: a message.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub edges: BTreeMap<String, BTreeMap<String, Number>>,
}

/// One end of a message's key: a block by its path, and perhaps its port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End<'a> {
    pub block: &'a str,
    pub port: Option<&'a str>,
}

/// The sender and the receiver of an edge's key, `sender>receiver`, where an
/// end is `block` or `block#port` (ADR-0035). `None` for a key that is not
/// written so.
pub fn ends(key: &str) -> Option<(End<'_>, End<'_>)> {
    fn end(text: &str) -> Option<End<'_>> {
        let (block, port) = match text.split_once('#') {
            Some((block, port)) => (block, Some(port)),
            None => (text, None),
        };
        let written = |part: &str| !part.is_empty() && !part.contains(['>', '#']);
        (written(block) && port.is_none_or(written)).then_some(End { block, port })
    }
    let (sender, receiver) = key.split_once('>')?;
    Some((end(sender)?, end(receiver)?))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ending {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn a_messages_key_names_its_sender_and_its_receiver() {
        let end = |block, port| End { block, port };
        assert_eq!(ends("x>f"), Some((end("x", None), end("f", None))));
        assert_eq!(
            ends("sub_1/f#prior>x"),
            Some((end("sub_1/f", Some("prior")), end("x", None)))
        );
        for key in ["x", "x>", ">f", "a>b>c", "x#>f", "#p>f", "x#a#b>f"] {
            assert_eq!(ends(key), None, "{key}");
        }
    }
}
