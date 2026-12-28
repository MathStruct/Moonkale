//! One Typst formula to an SVG, for math in Markdown (WP-36).
//!
//! A formula is untrusted content. Its world holds only the generated text:
//! no file is read and no package fetched, so the folder's preamble reaches it
//! as text. The formula must parse as exactly one equation, so it cannot
//! leave math mode by a stray `$`. Sizes are capped, compiles share the slots
//! and time budget of the document compiler, and the SVG is checked before it
//! leaves. Results are cached.

use crate::{bounded, to_diag, MoonkaleWorld, TIMEOUT};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use typst::syntax::SyntaxKind;
use typst_layout::PagedDocument;

/// The most source one formula may hold.
pub const MAX_FORMULA: usize = 16 * 1024;
/// The most source a folder's preamble may hold.
pub const MAX_PREAMBLE: usize = 16 * 1024;
/// The most formulas in one request.
pub const MAX_FORMULAS: usize = 64;
/// The most source in one request.
pub const MAX_BATCH: usize = 256 * 1024;
/// The most bytes of one SVG.
pub const MAX_SVG: usize = 1024 * 1024;
/// The most bytes (keys and results) the cache holds.
const MAX_CACHE: usize = 16 * 1024 * 1024;

/// The text size the formula is set at; the SVG's size is given in `em` of it.
const SIZE_PT: f64 = 10.0;
/// A colour no formula is likely to name, replaced by `currentColor`.
const INK: &str = "#010203";

/// An SVG, or why there is none.
pub type Rendered = Result<String, String>;

/// `(preamble, formula, display)`.
type Key = (String, String, bool);

/// Why `source` is not one formula's source, if it is not.
fn equation_source(tex: &str, display: bool) -> Result<String, String> {
    let tex = tex.trim();
    if tex.is_empty() {
        return Err("the formula is empty".into());
    }
    let equation = if display {
        format!("$ {tex}\n$")
    } else {
        format!("${tex}$")
    };
    let root = typst::syntax::parse(&equation);
    if let Some(error) = root.errors_and_warnings().0.first() {
        return Err(error.message.to_string());
    }
    let mut parts = root.children();
    match (parts.next(), parts.next()) {
        (Some(one), None) if one.kind() == SyntaxKind::Equation => Ok(equation),
        _ => Err("a `$` inside the formula ends it".into()),
    }
}

/// Compile one formula. Blocking: call it through [`compile_math`].
pub fn formula_to_svg(preamble: &str, tex: &str, display: bool) -> Rendered {
    if tex.len() > MAX_FORMULA || preamble.len() > MAX_PREAMBLE {
        return Err("the formula or the preamble is too large".into());
    }
    let equation = equation_source(tex, display)?;
    let text = format!(
        "#set page(width: auto, height: auto, margin: 1pt, fill: none)\n\
         #set text(size: {SIZE_PT}pt, fill: rgb(\"{INK}\"))\n\
         {preamble}\n\
         {equation}\n"
    );
    let world = MoonkaleWorld::sealed(text)?;
    let document = typst::compile::<PagedDocument>(&world)
        .output
        .map_err(|errors| {
            errors
                .iter()
                .map(|e| {
                    let d = to_diag(e);
                    match d.hint {
                        Some(hint) => format!("{} (hint: {hint})", d.message),
                        None => d.message,
                    }
                })
                .collect::<Vec<_>>()
                .join("; ")
        })?;
    let [page] = document.pages() else {
        return Err("a formula must fit on one page".into());
    };
    let svg = typst_svg::svg(page, &Default::default());
    if svg.len() > MAX_SVG {
        return Err("the rendered formula is too large".into());
    }
    if !inert(&svg) {
        return Err("the rendered formula holds a link, script or embedded page".into());
    }
    Ok(sized(&svg).replace(INK, "currentColor"))
}

/// Whether the SVG only draws: no script, handler, link or embedded page.
pub fn inert(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    lower.trim_start().starts_with("<svg")
        && !["<script", "javascript:", "<foreignobject", "<iframe", "<a "]
            .iter()
            .any(|bad| lower.contains(bad))
        && !lower
            .split(|c: char| c.is_whitespace())
            .any(|w| w.starts_with("on") && w.contains('='))
        && lower
            .split("href=\"")
            .skip(1)
            .all(|target| target.starts_with('#') || target.starts_with("data:image/"))
}

/// The root element's `width="…pt" height="…pt"` in `em` of the text size, so
/// the formula scales with the text around it.
fn sized(svg: &str) -> String {
    let Some((head, rest)) = svg.split_once('>') else {
        return svg.to_string();
    };
    let mut head = head.to_string();
    for name in [" width=\"", " height=\""] {
        let Some(at) = head.find(name) else { continue };
        let from = at + name.len();
        let Some(len) = head[from..].find('"') else {
            continue;
        };
        let value = &head[from..from + len];
        let Some(points) = value.strip_suffix("pt").and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        head.replace_range(from..from + len, &format!("{:.3}em", points / SIZE_PT));
    }
    format!("{head}>{rest}")
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Key, Rendered>,
    bytes: usize,
}

impl Cache {
    fn insert(&mut self, key: Key, value: Rendered) {
        let size = key.0.len()
            + key.1.len()
            + match &value {
                Ok(v) | Err(v) => v.len(),
            };
        if self.bytes + size > MAX_CACHE {
            self.entries.clear();
            self.bytes = 0;
        }
        if self.entries.insert(key, value).is_none() {
            self.bytes += size;
        }
    }
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Compile `formulas` (`(source, display)`) with the folder's `preamble`, in
/// order. A request over the caps is refused as a whole; a formula that fails
/// has its own message. The request as a whole has [`TIMEOUT`]. Needs a tokio
/// runtime.
pub async fn compile_math(
    preamble: String,
    formulas: Vec<(String, bool)>,
) -> Result<Vec<Rendered>, String> {
    let total: usize = formulas.iter().map(|f| f.0.len()).sum();
    if formulas.len() > MAX_FORMULAS || total > MAX_BATCH || preamble.len() > MAX_PREAMBLE {
        return Err("too many formulas, or too much source, in one request".into());
    }
    let started = Instant::now();
    let mut out = Vec::with_capacity(formulas.len());
    for (tex, display) in formulas {
        let key = (preamble.clone(), tex, display);
        let cached = cache()
            .lock()
            .ok()
            .and_then(|c| c.entries.get(&key).cloned());
        if let Some(found) = cached {
            out.push(found);
            continue;
        }
        let job = key.clone();
        let left = TIMEOUT.saturating_sub(started.elapsed());
        match bounded(left, move || formula_to_svg(&job.0, &job.1, job.2)).await {
            Ok(result) => {
                if let Ok(mut cache) = cache().lock() {
                    cache.insert(key, result.clone());
                }
                out.push(result);
            }
            // Out of time or a crashed compile: not a property of the formula.
            Err(why) => out.push(Err(why)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_renders_in_the_text_colour_and_scales_with_the_text() {
        for display in [false, true] {
            let svg = formula_to_svg("", "integral_0^1 x^2 dif x", display).unwrap();
            assert!(svg.starts_with("<svg"), "{svg}");
            assert!(svg.contains("currentColor") && !svg.contains(INK), "{svg}");
            let head = svg.split_once('>').unwrap().0;
            assert!(head.contains("em\"") && !head.contains("pt\""), "{head}");
        }
        // Fraction lines are strokes in the text colour too.
        assert!(!formula_to_svg("", "frac(a, b)", true)
            .unwrap()
            .contains(INK));
    }

    #[test]
    fn the_preamble_defines_names_for_formulas() {
        assert!(formula_to_svg("", "half", false).is_err());
        assert!(formula_to_svg("#let half = $1/2$", "half", false).is_ok());
    }

    #[test]
    fn a_formula_reads_no_file_and_cannot_leave_math() {
        for tex in [
            r#"#read("/etc/hostname")"#,
            r#"#image("x.png")"#,
            r#"#import "x.typ": y"#,
            r#"#import "@preview/cetz:0.3.0""#,
            "x$ #read(\"/etc/hostname\") $y",
            "x // comment",
            "x \\",
            "",
        ] {
            let inline = formula_to_svg("", tex, false);
            if tex == "x // comment" {
                // The comment would swallow the closing `$`.
                assert!(inline.is_err(), "{inline:?}");
                continue;
            }
            assert!(inline.is_err(), "{tex:?}: {inline:?}");
        }
        assert!(formula_to_svg(r#"#let a = read("/etc/hostname")"#, "x", false).is_err());
    }

    #[test]
    fn links_and_oversized_sources_are_refused() {
        assert!(formula_to_svg("", r#"#link("https://example.org")[x]"#, false).is_err());
        assert!(formula_to_svg("", &"a ".repeat(MAX_FORMULA), false).is_err());
        assert!(!inert("<svg><a href=\"https://x\"></a></svg>"));
        assert!(!inert("<svg><use href=\"https://x\"/></svg>"));
        assert!(!inert("<svg onload=\"x\"></svg>"));
        assert!(inert("<svg><use xlink:href=\"#g1\"/></svg>"));
    }

    #[tokio::test]
    async fn a_batch_answers_each_formula_and_is_capped() {
        let out = compile_math(
            String::new(),
            vec![("alpha".into(), false), ("frac(".into(), false)],
        )
        .await
        .unwrap();
        assert!(out[0].is_ok() && out[1].is_err(), "{out:?}");
        let many = vec![("x".to_string(), false); MAX_FORMULAS + 1];
        assert!(compile_math(String::new(), many).await.is_err());
    }
}
