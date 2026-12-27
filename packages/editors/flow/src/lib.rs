//! # moonkale-editor-flow
//!
//! A flow is a graph with a *schema*: block kinds with typed input/output
//! ports, and wires that must respect port types
//! (`moonkale_ext_api::flow`). It is stored as `*.flow.json` in the folder
//! and edited here on the graph engine's canvas (spec 031 stage 7 /
//! ADR-0018 — one engine serves graph exploration and flow editing) with
//! a palette, typed wiring (a mismatch is refused), a parameter editor
//! for the selected block, validation and **codegen** through whichever
//! library the blocks came from.
//!
//! Block libraries are extension contributions
//! (`Extension::flow_libraries`); this crate ships none. The Lux.jl library
//! is the optional `moonkale-ext-lux` extension — off by default.
//!
//! Vault: `editors/Flow Editor.md`.

mod extension;
mod messages;
mod panel;
mod run;
mod start;

/// This crate's strings (spec 030): English, German, Chinese.
pub(crate) static L: moonkale_ext_api::i18n::Locales = &[
    ("en", include_str!("../locales/en.ftl")),
    ("de", include_str!("../locales/de.ftl")),
    ("zh-CN", include_str!("../locales/zh-CN.ftl")),
];

pub use extension::{is_flow, FlowExtension, EDITOR_PREFIX};
pub use panel::FlowPanel;
