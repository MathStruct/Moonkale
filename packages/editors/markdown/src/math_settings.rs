//! Which renderer a document's formulas try (WP-36): the settings, then the
//! folder's `.moonkale/markdown.json`, then the document's front matter. Each
//! holds the same `math` object; later layers win per field.

use moonkale_ext_api::MathFile;
use moonkale_math::{Language, Preference};
use serde::Deserialize;

/// The folder's Markdown settings, relative to the folder root.
pub const MARKDOWN_FILE: &str = ".moonkale/markdown.json";
/// The most of that file that is read.
const MAX_FILE: usize = 16 * 1024;

#[derive(Default, Deserialize)]
#[serde(default)]
struct MarkdownFile {
    math: MathFile,
}

/// The `math` object of `.moonkale/markdown.json`.
pub fn folder(text: &str) -> Result<MathFile, String> {
    if text.len() > MAX_FILE {
        return Err(format!("over {MAX_FILE} bytes"));
    }
    serde_json::from_str::<MarkdownFile>(text)
        .map(|f| f.math)
        .map_err(|e| e.to_string())
}

/// The layers, the first first, as the classifier reads them.
pub fn preference(layers: [&MathFile; 3]) -> Preference {
    let mut merged = MathFile::default();
    for layer in layers {
        merged.overlay(layer);
    }
    let default = Preference::default();
    Preference {
        first: merged
            .order
            .iter()
            .flatten()
            .find_map(|name| language(name))
            .unwrap_or(default.first),
        force: merged.force.flatten().as_deref().and_then(language),
    }
}

fn language(name: &str) -> Option<Language> {
    match name {
        "latex" => Some(Language::Latex),
        "typst" => Some(Language::Typst),
        _ => None,
    }
}

/// The `math:` of a document's front matter (`yaml`, without the `---`
/// lines). Only what the settings need is read of YAML:
///
/// ```yaml
/// math:
///   force: typst          # or latex, null
///   order: [typst, latex] # or a list of `- ` lines
/// ```
///
/// and the one-line `math: { force: typst }`.
pub fn front_matter(yaml: &str) -> MathFile {
    let mut out = MathFile::default();
    let mut lines = yaml.lines().map(code).filter(|l| !l.trim().is_empty());
    let Some(value) = lines.find_map(|l| l.strip_prefix("math:")) else {
        return out;
    };
    let value = value.trim();
    if let Some(flow) = value.strip_prefix('{') {
        let flow = flow.strip_suffix('}').unwrap_or(flow);
        // A comma inside `[…]` does not end a field.
        let mut depth = 0i32;
        for field in flow.split(|c| {
            depth += i32::from(c == '[') - i32::from(c == ']');
            c == ',' && depth == 0
        }) {
            if let Some((key, value)) = field.split_once(':') {
                set(&mut out, key.trim(), value.trim());
            }
        }
        return out;
    }
    if !value.is_empty() {
        return out;
    }
    let mut listing = false;
    let mut indent = None;
    for line in lines.take_while(|l| l.starts_with([' ', '\t'])) {
        let text = line.trim();
        let depth = line.len() - line.trim_start().len();
        if listing {
            if let Some(item) = text.strip_prefix("- ") {
                out.order
                    .get_or_insert_default()
                    .push(scalar(item).to_string());
                continue;
            }
            listing = false;
        }
        // Keys of a deeper block are not ours.
        if depth != *indent.get_or_insert(depth) {
            continue;
        }
        if let Some((key, value)) = text.split_once(':') {
            let value = value.trim();
            listing = key.trim() == "order" && value.is_empty();
            set(&mut out, key.trim(), value);
        }
    }
    out
}

/// A line without its comment.
fn code(line: &str) -> &str {
    let end = line
        .match_indices('#')
        .find(|&(at, _)| at == 0 || line[..at].ends_with([' ', '\t']))
        .map_or(line.len(), |(at, _)| at);
    line[..end].trim_end()
}

fn scalar(value: &str) -> &str {
    value.trim().trim_matches(['"', '\''])
}

fn set(out: &mut MathFile, key: &str, value: &str) {
    match key {
        "force" if !value.is_empty() => {
            let value = scalar(value);
            out.force = Some((!matches!(value, "null" | "~")).then(|| value.to_string()));
        }
        "order" => {
            if let Some(list) = value.strip_prefix('[') {
                let list = list.strip_suffix(']').unwrap_or(list);
                out.order = Some(list.split(',').map(|v| scalar(v).to_string()).collect());
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(order: &[&str], force: Option<Option<&str>>) -> MathFile {
        MathFile {
            order: (!order.is_empty()).then(|| order.iter().map(|s| s.to_string()).collect()),
            force: force.map(|f| f.map(str::to_string)),
        }
    }

    #[test]
    fn front_matter_is_read_in_its_forms() {
        let typst = file(&["typst", "latex"], Some(Some("typst")));
        for yaml in [
            "math:\n  order: [typst, latex]\n  force: typst",
            "title: x\nmath: # formulas\n    force: \"typst\" # always\n    order:\n      - typst\n      - 'latex'\ntags: [a]",
            "math: { force: typst, order: [typst, latex] }",
        ] {
            assert_eq!(front_matter(yaml), typst, "{yaml:?}");
        }
        assert_eq!(front_matter("math:\n  force: null"), file(&[], Some(None)));
        assert_eq!(
            front_matter("math:\n  force:\nforce: latex"),
            file(&[], None)
        );
        for yaml in [
            "",
            "title: math",
            "math: true",
            "other:\n  math:\n    force: typst",
            "math:\n  nested:\n    force: typst",
        ] {
            assert!(
                front_matter(yaml).is_empty() || yaml.contains("nested"),
                "{yaml:?}"
            );
        }
        assert!(front_matter("math:\n  nested:\n    force: typst").is_empty());
    }

    #[test]
    fn the_folder_file_is_the_math_object() {
        let text = r#"{"math":{"order":["typst"],"force":null,"katex_macros":"x"},"other":1}"#;
        assert_eq!(folder(text).unwrap(), file(&["typst"], Some(None)));
        assert!(folder("{}").unwrap().is_empty());
        assert!(folder("{").is_err());
        assert!(folder(&" ".repeat(MAX_FILE + 1)).is_err());
    }

    #[test]
    fn later_layers_win_and_unknown_words_are_the_defaults() {
        let none = MathFile::default();
        assert_eq!(preference([&none, &none, &none]), Preference::default());
        let user = file(&["typst"], Some(Some("typst")));
        let folder = file(&[], Some(None));
        let page = file(&["bogus", "latex"], None);
        let p = preference([&user, &folder, &none]);
        assert_eq!((p.first, p.force), (Language::Typst, None));
        let p = preference([&user, &folder, &page]);
        assert_eq!((p.first, p.force), (Language::Latex, None));
        let p = preference([&user, &none, &file(&[], Some(Some("x")))]);
        assert_eq!(p.force, None);
    }
}
