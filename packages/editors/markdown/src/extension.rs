use crate::links_panel::LinksPanel;
use crate::rich::RichPanel;
use crate::typst_preview::TypstPreviewPanel;
use crate::L;
use dioxus::prelude::*;
use moonkale_code_view::{lsp::LspManager, CodeEditorPanel, RustCodeEditorPanel};
use moonkale_ext_api::prelude::*;
use moonkale_ext_api::{i18n::Locales, t};
use std::collections::HashMap;

pub const PANEL_ID: &str = "links";
pub const PREVIEW_ID: &str = "typst-preview";
/// Same scheme as the code editor so tabs, closing and `active_panel` agree.
pub const EDITOR_PREFIX: &str = "editor:";

/// `.md` / `.markdown` documents are this extension's (Source | Rich).
pub fn is_markdown(node: &Node) -> bool {
    let k = node.native_key.to_ascii_lowercase();
    k.ends_with(".md") || k.ends_with(".markdown")
}

pub struct LinksExtension {
    /// Documents whose mode the user chose by hand (per window): `true` =
    /// Rich, `false` = Source; the rest follow `editor.markdown_rich`.
    rich: Signal<HashMap<NodeId, bool>>,
}

impl Default for LinksExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl LinksExtension {
    pub fn new() -> Self {
        Self {
            rich: Signal::new_in_scope(HashMap::new(), ScopeId::ROOT),
        }
    }
}

impl Extension for LinksExtension {
    fn locales(&self) -> Locales {
        L
    }

    fn commands(&self, ws: Workspace) -> Vec<moonkale_ext_api::CommandContribution> {
        use moonkale_ext_api::CommandContribution as Command;
        vec![
            Command::new("markdown.toggleMode", t!(ws, L, "md-toggle-mode")),
            Command::new("markdown.normaliseMath", t!(ws, L, "md-normalise-math")),
            Command::new(
                "markdown.normaliseMathBackslashes",
                t!(ws, L, "md-normalise-math-backslashes"),
            ),
        ]
    }

    fn run_command(&self, id: &str, ws: Workspace) {
        use moonkale_math::Target;
        match id {
            "markdown.normaliseMath" => {
                return crate::normalise_command::run(ws, Target::Dollars);
            }
            "markdown.normaliseMathBackslashes" => {
                return crate::normalise_command::run(ws, Target::Backslashes);
            }
            "markdown.toggleMode" => {}
            _ => return,
        }
        let Some((node, doc)) = ws.active_document() else {
            return;
        };
        if !is_markdown(&doc.peek().node) {
            return;
        }
        let current = self
            .rich
            .peek()
            .get(&node)
            .copied()
            .unwrap_or(ws.settings.resolved.peek().editor.markdown_rich);
        let mut rich = self.rich;
        rich.with_mut(|modes| {
            modes.insert(node, !current);
        });
    }

    fn manifest(&self) -> Manifest {
        Manifest::optional(
            "dev.moonkale.editor-markdown",
            "Markdown",
            "Links panel, Source | Rich markdown tabs, Typst preview.",
        )
    }

    fn panels(&self, ws: Workspace) -> Vec<PanelContribution> {
        let mut panels =
            vec![
                PanelContribution::new(PANEL_ID, t!(ws, L, "links-title"), PanelHome::Side)
                    .closable(true)
                    .activity(
                        Activity::new("links", 30, t!(ws, L, "links-title")).phone_secondary(),
                    ),
            ];
        // A preview tab exists while any .typ document is open and the platform can compile.
        let any_typ = ws
            .docs
            .open
            .read()
            .iter()
            .any(|(_, d)| d.read().node.native_key.ends_with(".typ"));
        if any_typ && ws.compile_typst().is_some() {
            panels.push(
                PanelContribution::new(PREVIEW_ID, t!(ws, L, "typst-preview"), PanelHome::Main)
                    .closable(true),
            );
        }
        // Markdown documents: one editor tab each (Source | Rich).
        for (id, doc) in ws.docs.open.read().iter() {
            let d = doc.read();
            if is_markdown(&d.node) {
                panels.push(
                    PanelContribution::new(
                        format!("{EDITOR_PREFIX}{id}"),
                        d.node.label.clone(),
                        PanelHome::Main,
                    )
                    .closable(true)
                    .dirty(d.dirty())
                    .node(*id),
                );
            }
        }
        panels
    }

    /// Its own format, above the code editors (Milestone 18 phase 2).
    fn claims(&self, node: &moonkale_core::Node) -> Option<u8> {
        (is_markdown(node)).then_some(50)
    }

    fn preview(
        &self,
        panel_id: &str,
        ws: Workspace,
        _size: moonkale_ext_api::preview::PreviewSize,
    ) -> Option<Element> {
        moonkale_ext_api::preview::document(ws, panel_id)
    }

    fn render(&self, panel_id: &str, ws: Workspace) -> Element {
        if panel_id == PREVIEW_ID {
            return rsx! { TypstPreviewPanel { ws } };
        }
        if let Some(node) = panel_id
            .strip_prefix(EDITOR_PREFIX)
            .and_then(|s| s.parse::<NodeId>().ok())
        {
            return rsx! { MarkdownPanel { ws, node, lsp: LspManager::for_workspace(ws), rich: self.rich } };
        }
        rsx! { LinksPanel { ws } }
    }

    fn on_panel_closed(&self, panel_id: &str, ws: Workspace) {
        if let Some(node) = panel_id
            .strip_prefix(EDITOR_PREFIX)
            .and_then(|s| s.parse::<NodeId>().ok())
        {
            ws.close_node(node);
        }
    }

    // Milestone 13: the markdown editor's settings live with the extension.
    fn settings(&self, ws: Workspace, target: SettingsTarget) -> Option<Element> {
        let (first, force) = {
            let p = crate::math_settings::preference([
                &ws.settings.resolved.read().math,
                &Default::default(),
                &Default::default(),
            ]);
            let name = |l| match l {
                moonkale_math::Language::Latex => "latex",
                moonkale_math::Language::Typst => "typst",
            };
            (name(p.first), p.force.map_or("auto", name))
        };
        let (rich, size, font, code_font) = {
            let s = ws.settings.resolved.read();
            (
                s.editor.markdown_rich,
                s.editor.rich_font_size,
                s.editor.rich_font.clone(),
                s.editor.rich_code_font.clone(),
            )
        };
        Some(rsx! {
            label { class: "mk-settings-check",
                input { r#type: "checkbox", checked: rich,
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| { let v = e.checked(); ws.update_settings_in(target, move |f| f.editor.markdown_rich = Some(v)); } )}
                {t!(ws, L, "md-open-rich")}
            }
            // Which renderer draws a formula (WP-36).
            label { class: "mk-settings-field", {t!(ws, L, "md-math-order")}
                select { class: "mk-input mk-settings-math-order",
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                        let order = match e.value().as_str() {
                            "typst" => ["typst", "latex"],
                            _ => ["latex", "typst"],
                        };
                        ws.update_settings_in(target, move |f| f.math.order = Some(order.map(String::from).to_vec()));
                    }),
                    option { value: "latex", selected: first == "latex", {t!(ws, L, "md-math-latex")} }
                    option { value: "typst", selected: first == "typst", {t!(ws, L, "md-math-typst")} }
                }
            }
            label { class: "mk-settings-field", {t!(ws, L, "md-math-force")}
                select { class: "mk-input mk-settings-math-force",
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| {
                        let force = Some(e.value()).filter(|v| v != "auto");
                        ws.update_settings_in(target, move |f| f.math.force = Some(force));
                    }),
                    option { value: "auto", selected: force == "auto", {t!(ws, L, "md-math-force-auto")} }
                    option { value: "latex", selected: force == "latex", {t!(ws, L, "md-math-latex")} }
                    option { value: "typst", selected: force == "typst", {t!(ws, L, "md-math-typst")} }
                }
            }
            // Typography of the rich editor (Prompt23).
            label { class: "mk-settings-field", {t!(ws, L, "md-font-size")}
                input { class: "mk-input mk-settings-rich-size", r#type: "number", min: "8", max: "48", value: "{size}",
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| { if let Ok(v) = e.value().parse::<u32>() { ws.update_settings_in(target, move |f| f.editor.rich_font_size = Some(v)); } } )}
            }
            label { class: "mk-settings-field", {t!(ws, L, "md-font")}
                input { class: "mk-input mk-settings-rich-font", value: "{font}", placeholder: t!(ws, L, "md-font-placeholder"),
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| { let v = e.value(); ws.update_settings_in(target, move |f| f.editor.rich_font = if v.trim().is_empty() { None } else { Some(v) }); } )}
            }
            label { class: "mk-settings-field", {t!(ws, L, "md-code-font")}
                input { class: "mk-input mk-settings-rich-code-font", value: "{code_font}", placeholder: t!(ws, L, "md-code-font-placeholder"),
                    onchange: moonkale_ext_api::crash::event(move |e: dioxus::prelude::FormEvent| { let v = e.value(); ws.update_settings_in(target, move |f| f.editor.rich_code_font = if v.trim().is_empty() { None } else { Some(v) }); } )}
            }
        })
    }
}

/// Source (CodeMirror) or Rich (Milkdown) for one markdown document.
#[component]
fn MarkdownPanel(
    ws: Workspace,
    node: NodeId,
    lsp: LspManager,
    rich: Signal<HashMap<NodeId, bool>>,
) -> Element {
    // The user's choice for this document, else the setting (spec 021).
    let is_rich = rich
        .read()
        .get(&node)
        .copied()
        .unwrap_or_else(|| ws.settings.resolved.read().editor.markdown_rich);
    rsx! {
        div { class: "mk-md", "data-document-id": "{node}",
            div { class: "mk-md-modes",
                button { class: if !is_rich { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| { rich.with_mut(|r| { r.insert(node, false); }); }), title: t!(ws, L, "md-source-title"), {t!(ws, L, "md-source")} }
                button { class: if is_rich { "mk-btn mk-btn-on" } else { "mk-btn" }, onclick: moonkale_ext_api::crash::event(move |_| { rich.with_mut(|r| { r.insert(node, true); }); }), title: t!(ws, L, "md-rich-title"), {t!(ws, L, "md-rich")} }
            }
            div { class: "mk-md-body",
                if is_rich {
                    RichPanel { ws, node }
                } else if ws.editor_for(node) == "native" {
                    RustCodeEditorPanel { ws, node, lsp }
                } else {
                    CodeEditorPanel { ws, node, lsp }
                }
            }
        }
    }
}
