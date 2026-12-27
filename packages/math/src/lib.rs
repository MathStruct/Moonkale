//! Math in Markdown (WP-36, slice 1): one parser for every delimiter the
//! specification names. Code spans and blocks, HTML, link destinations and
//! front matter never hold math. A delimiter that does not close inside its
//! block is text. Offsets refer to the original source; nothing is rewritten.
//!
//! The spec: `markdown/editors/Math Delimiters and Renderers.md`.

mod scan;
#[cfg(test)]
mod tests;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// The most source a formula body may hold (the renderers' bound).
pub const MAX_BODY: usize = 16 * 1024;

/// Which spelling of the delimiters a formula had. The file is kept as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delimiter {
    /// `$…$`, inline.
    Dollar,
    /// `$$…$$`, display (inline too when on one line inside text).
    DoubleDollar,
    /// `` $`…`$ `` (GitLab), inline.
    Backtick,
    /// `\(…\)`, inline.
    Paren,
    /// `\[…\]`, display.
    Bracket,
    /// `\\(…\\)`: Markdown that escaped its backslashes, inline.
    EscapedParen,
    /// `\\[…\\]`, display.
    EscapedBracket,
    /// A ```` ```math ```` fence, display.
    Fence,
    /// A bare `\begin{equation}…\end{equation}` (and the other environments
    /// the spec names), display. The body is the whole environment.
    Environment,
}

/// A formula's language, when the source says so (`$$typst …$$`, ```` ```math typst ````).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Latex,
    Typst,
}

/// One formula found in a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Formula {
    /// The whole span, delimiters included.
    pub range: Range<usize>,
    /// The formula's source, without delimiters and without a language marker.
    pub body: Range<usize>,
    pub display: bool,
    pub delimiter: Delimiter,
    pub forced: Option<Language>,
}

/// Every formula of `source`, in source order and disjoint.
pub fn find(source: &str) -> Vec<Formula> {
    // NUL, vertical tab and form feed never reach the parser (P-212): the
    // presentation falls back to the source instead.
    if source.contains(['\0', '\u{b}', '\u{c}']) {
        return Vec::new();
    }
    let bytes = source.as_bytes();
    let mut masked = vec![false; bytes.len()];
    let mut regions: Vec<Range<usize>> = Vec::new();
    let mut codes: Vec<Range<usize>> = Vec::new();
    let mut formulas: Vec<Formula> = Vec::new();
    let mut region: Option<Range<usize>> = None;
    let mut block: Option<Block> = None;
    // The start of the innermost block: a region opens there, so that the
    // backslash of an escape (which pulldown's text leaves out) is inside it.
    let mut block_start = 0usize;

    let options = Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_STRIKETHROUGH;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if let Some(open) = block.as_mut() {
            match &event {
                Event::Text(_) => {
                    open.text = Some(match open.text.take() {
                        None => range.clone(),
                        Some(prev) => prev.start..range.end,
                    });
                }
                Event::End(TagEnd::CodeBlock) => {
                    let open = block.take().expect("a code block is open");
                    if let Some(found) = fence(source, &open) {
                        formulas.push(found);
                    }
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Text(_) | Event::SoftBreak | Event::HardBreak => {
                extend(&mut region, &range, block_start)
            }
            Event::Code(_) => {
                mask(&mut masked, &range);
                codes.push(range.clone());
                extend(&mut region, &range, block_start);
            }
            Event::InlineHtml(_) => {
                mask(&mut masked, &range);
                extend(&mut region, &range, block_start);
            }
            Event::Html(_) => {
                mask(&mut masked, &range);
                close(&mut region, &mut regions);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                close(&mut region, &mut regions);
                let info = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                block = Some(Block {
                    range: range.clone(),
                    info,
                    text: None,
                });
            }
            Event::Start(Tag::MetadataBlock(_)) => {
                close(&mut region, &mut regions);
                mask(&mut masked, &range);
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                // A link's destination (and title) is not prose.
                let text = &source[range.clone()];
                if text.starts_with('<') {
                    mask(&mut masked, &range);
                } else if let Some(at) = text.rfind("](") {
                    mask(&mut masked, &(range.start + at + 1..range.end));
                }
                extend(&mut region, &range, block_start);
            }
            Event::Start(tag) if !is_inline(&tag) => {
                block_start = range.start;
                close(&mut region, &mut regions);
            }
            Event::End(tag) if !is_inline_end(&tag) => close(&mut region, &mut regions),
            _ => {}
        }
    }
    close(&mut region, &mut regions);

    for region in regions {
        let mut buf = bytes[region.clone()].to_vec();
        for (i, byte) in buf.iter_mut().enumerate() {
            if masked[region.start + i] {
                *byte = 0;
            }
        }
        let inside: Vec<Range<usize>> = codes
            .iter()
            .filter(|c| c.start >= region.start && c.end <= region.end)
            .map(|c| c.start - region.start..c.end - region.start)
            .collect();
        for found in scan::scan(&buf, &bytes[region.clone()], &inside) {
            formulas.push(found.shifted(region.start));
        }
    }
    formulas.sort_by_key(|f| f.range.start);
    formulas
}

/// A code block being read: its span, its info string and the span of its text.
struct Block {
    range: Range<usize>,
    info: String,
    text: Option<Range<usize>>,
}

/// The ```` ```math ```` fence: a display formula whose body is its text.
fn fence(source: &str, block: &Block) -> Option<Formula> {
    let mut words = block.info.split_whitespace();
    if words.next() != Some("math") {
        mask_none();
        return None;
    }
    let forced = forced_language(words.next());
    let body = block
        .text
        .clone()
        .unwrap_or(block.range.end..block.range.end);
    if body.len() > MAX_BODY {
        return None;
    }
    // The body is the code text; the whole fence (its backticks included) is the span.
    let _ = source;
    Some(Formula {
        range: block.range.clone(),
        body,
        display: true,
        delimiter: Delimiter::Fence,
        forced,
    })
}

fn mask_none() {}

fn forced_language(word: Option<&str>) -> Option<Language> {
    match word {
        Some("typst") => Some(Language::Typst),
        Some("latex") => Some(Language::Latex),
        _ => None,
    }
}

fn is_inline(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

fn is_inline_end(tag: &TagEnd) -> bool {
    matches!(
        tag,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

fn mask(masked: &mut [bool], range: &Range<usize>) {
    for byte in &mut masked[range.clone()] {
        *byte = true;
    }
}

fn extend(region: &mut Option<Range<usize>>, range: &Range<usize>, block_start: usize) {
    *region = Some(match region.take() {
        None => block_start.min(range.start)..range.end,
        Some(prev) => prev.start..range.end.max(prev.end),
    });
}

fn close(region: &mut Option<Range<usize>>, regions: &mut Vec<Range<usize>>) {
    if let Some(region) = region.take() {
        regions.push(region);
    }
}
