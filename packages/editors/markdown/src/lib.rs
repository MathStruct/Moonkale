//! # moonkale-editor-markdown
//!
//! Knowledge editing. **Milestone 2** ships the part that needs the index:
//! a *Links* panel showing the active document's backlinks (pages that link
//! here), outgoing links, and unresolved targets — all read from the index
//! source, so it works for any file the extractors understand.
//!
//! Still design notes (vault `editors/Markdown and Typst Editor.md`):
//! WYSIWYG via a `RichTextBackend` (Milkdown), the Rust-side block model,
//! link completion and rename propagation, Typst preview.

pub mod extension;
pub mod links_panel;
mod math;
mod math_settings;
mod normalise_command;
pub mod rich;
pub mod server;
pub mod typst_preview;

/// This crate's strings (spec 030): English, German, Chinese.
pub(crate) static L: moonkale_ext_api::i18n::Locales = &[
    ("en", include_str!("../locales/en.ftl")),
    ("de", include_str!("../locales/de.ftl")),
    ("zh-CN", include_str!("../locales/zh-CN.ftl")),
];

pub use extension::{is_markdown, LinksExtension};
pub use links_panel::LinksPanel;
pub use server::{compile_math, compile_typst, remote_math, remote_typst};
pub use typst_preview::TypstPreviewPanel;
