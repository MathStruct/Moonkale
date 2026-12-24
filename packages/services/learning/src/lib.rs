//! Learning with the flashcards and exercises of the MathStruct sites.
//!
//! The formats and the dates are **Q-SPEC-003** of `MathStruct/Icosahedrite`, shared with the
//! learning app (`MathStruct/Learning`); `§` below refers to it. `tests/histories.json` is the
//! app's file of histories and the days that must follow from them.
//!
//! Pure: no I/O, no storage, no clock. What the sites publish is content, not code: sizes are
//! bounded ([`items`]) and HTML is rebuilt from an allow-list ([`html`]).

pub mod dates;
pub mod events;
pub mod html;
pub mod items;
pub mod queue;
