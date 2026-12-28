//! A running model as Moonkale sees it (WP-38, LT-10, LT-12): the lines a
//! run sends ([`Message`]), its recent steps in memory ([`Live`]), its
//! record in the state store ([`Recorder`]), a record read back ([`Past`]) and
//! the runs found in the output of the terminals ([`LiveRuns`]). Design: vault
//! `decisions/ADR-0035 What a running model sends.md`.
//!
//! What arrives was written by another program, so nothing here trusts it:
//! every size has a limit, and a line that cannot be used is counted, not
//! fatal. The caller gives the bytes and the time.

mod curve;
mod live;
mod message;
mod past;
mod record;
mod runs;

pub use curve::Curve;
pub use live::{
    Change, Live, Values, KEYS, LINE_BYTES, NAME_BYTES, OUTPUTS, WINDOW_BYTES, WINDOW_STEPS,
};
pub use message::{ends, End, Ending, Message, Number, Start, Step, VERSION};
pub use past::Past;
pub use record::{head, Recorder, EVERY_MS, SERIES};
pub use runs::{LiveRuns, News, RunKey, Seen, Slot, State, Tap, RUNS};
