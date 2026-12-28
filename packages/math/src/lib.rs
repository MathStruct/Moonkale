//! Math in Markdown (WP-36): one parser for every delimiter the specification
//! names. Code spans and blocks, HTML, link destinations and front matter never
//! hold math. A delimiter that does not close inside its block is text. Offsets
//! refer to the original source; nothing is rewritten. `Formula::text` gives the
//! formula's text without the container prefixes (quote markers, list
//! indentation) that sit inside its span.
//!
//! The spec: `markdown/editors/Math Delimiters and Renderers.md`.

mod classify;
#[cfg(test)]
mod classify_tests;
mod guard;
mod names;
mod normalise;
mod protect;
mod scan;
#[cfg(test)]
mod tests;

pub use classify::{classify, Choice, Evidence, LatexSignal, Preference, Reason, TypstSignal};
pub use normalise::{normalise, Change, Normalised, Target, MAX_SOURCE};
pub use protect::{protect, restore, unwrap_code, Protected, BLOCK_LANGUAGE, MARK};
pub use scan::split_marker;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::borrow::Cow;
use std::ops::Range;

/// The most source a formula body may hold (the renderers' bound).
pub const MAX_BODY: usize = 16 * 1024;

/// Which spelling of the delimiters a formula had. The file is kept as written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delimiter {
    /// `$…$`, inline.
    Dollar,
    /// `$$…$$`: display when it stands alone on its line, inline when other
    /// text stands on the same line.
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
    /// The formula's source span, without delimiters and without a language
    /// marker. It may hold container prefixes; `text` leaves them out.
    pub body: Range<usize>,
    pub display: bool,
    pub delimiter: Delimiter,
    pub forced: Option<Language>,
    /// Byte ranges inside `body` that are container prefixes (quote markers,
    /// list indentation) at the start of a line.
    strips: Vec<Range<usize>>,
}

impl Formula {
    /// The formula's text: its body without the container prefixes. Borrowed
    /// when there are none.
    pub fn text<'a>(&self, source: &'a str) -> Cow<'a, str> {
        if self.strips.is_empty() {
            return Cow::Borrowed(&source[self.body.clone()]);
        }
        let mut out = String::with_capacity(self.body.len());
        let mut at = self.body.start;
        for strip in &self.strips {
            out.push_str(&source[at..strip.start]);
            at = strip.end;
        }
        out.push_str(&source[at..self.body.end]);
        Cow::Owned(out)
    }
}

/// Every formula of `source`, in source order and disjoint.
pub fn find(source: &str) -> Vec<Formula> {
    find_counted(source).0
}

/// `find`, also returning the work done (for the linearity tests).
pub(crate) fn find_counted(source: &str) -> (Vec<Formula>, usize) {
    // NUL, vertical tab and form feed never reach the parser (P-212): the
    // presentation falls back to the source instead.
    if source.contains(['\0', '\u{b}', '\u{c}']) {
        return (Vec::new(), 0);
    }
    guard::guard(|| collect(source)).unwrap_or((Vec::new(), 0))
}

fn collect(source: &str) -> (Vec<Formula>, usize) {
    let bytes = source.as_bytes();
    let mut masked = vec![false; bytes.len()];
    let mut regions: Vec<Range<usize>> = Vec::new();
    let mut codes: Vec<Range<usize>> = Vec::new();
    // Every span of text or code the parser gave, in source order. A line
    // prefix is a byte the parser did not give as content.
    let mut pieces: Vec<Range<usize>> = Vec::new();
    let mut formulas: Vec<Formula> = Vec::new();
    let mut region: Option<Range<usize>> = None;
    let mut block: Option<Block> = None;
    // The start of the innermost block: a region opens there, so that the
    // backslash of an escape (which pulldown's text leaves out) is inside it.
    let mut block_start = 0usize;
    // Where the last block ended: no region starts before it, so a stale
    // `block_start` (text after a nested block) cannot reach back into it.
    let mut floor = 0usize;
    let mut metadata = false;

    let options = Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        if let Some(open) = block.as_mut() {
            match &event {
                Event::Text(_) => {
                    pieces.push(range.clone());
                    open.text = Some(match open.text.take() {
                        None => range.clone(),
                        Some(prev) => prev.start..range.end,
                    });
                }
                Event::End(TagEnd::CodeBlock) => {
                    let open = block.take().expect("a code block is open");
                    formulas.extend(fence(&open));
                }
                _ => {}
            }
            continue;
        }
        if metadata {
            metadata = !matches!(event, Event::End(TagEnd::MetadataBlock(_)));
            continue;
        }
        let start = block_start.max(floor);
        match event {
            Event::Text(_) => {
                pieces.push(range.clone());
                extend(&mut region, &range, start);
            }
            Event::SoftBreak | Event::HardBreak => extend(&mut region, &range, start),
            Event::Code(_) => {
                mask(&mut masked, &range);
                codes.push(range.clone());
                pieces.push(range.clone());
                extend(&mut region, &range, start);
            }
            Event::InlineHtml(_) => {
                mask(&mut masked, &range);
                pieces.push(range.clone());
                extend(&mut region, &range, start);
            }
            Event::Html(_) => {
                mask(&mut masked, &range);
                close(&mut region, &mut regions);
                floor = range.end;
            }
            Event::Rule => floor = range.end,
            Event::Start(Tag::CodeBlock(kind)) => {
                close(&mut region, &mut regions);
                floor = range.end;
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
                floor = range.end;
                metadata = true;
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                // A link's destination (and title) is not prose.
                let text = &source[range.clone()];
                if text.starts_with('<') {
                    mask(&mut masked, &range);
                } else if let Some(at) = text.rfind("](") {
                    mask(&mut masked, &(range.start + at + 1..range.end));
                }
                extend(&mut region, &range, start);
            }
            Event::Start(tag) if !is_inline(&tag) => {
                block_start = range.start;
                close(&mut region, &mut regions);
            }
            Event::End(tag) if !is_inline_end(&tag) => {
                close(&mut region, &mut regions);
                floor = range.end;
            }
            _ => {}
        }
    }
    close(&mut region, &mut regions);

    let mut work = 0;
    for region in regions {
        let mut buf = bytes[region.clone()].to_vec();
        for (i, byte) in buf.iter_mut().enumerate() {
            if masked[region.start + i] {
                *byte = 0;
            }
        }
        // Codes are in source order, so a region's codes are a slice.
        let lo = codes.partition_point(|c| c.start < region.start);
        let hi = codes.partition_point(|c| c.start < region.end);
        let inside: Vec<Range<usize>> = codes[lo..hi]
            .iter()
            .filter(|c| c.end <= region.end)
            .map(|c| c.start - region.start..c.end - region.start)
            .collect();
        let (found, steps) = scan::scan(&buf, &bytes[region.clone()], inside);
        work += steps;
        formulas.extend(found.into_iter().map(|f| f.shifted(region.start)));
    }

    formulas.sort_by_key(|f| f.range.start);
    // A `$$…$$` is display when it starts its line's content (after any
    // container prefix or task marker) and only white space follows it on its
    // last line. The line start moves forward with the formulas, so each byte
    // is read once.
    let mut rest = RestOfLine::default();
    let mut cursor = 0usize;
    let mut line_start = 0usize;
    for formula in &mut formulas {
        if formula.delimiter == Delimiter::DoubleDollar {
            let start = formula.range.start;
            if let Some(at) = bytes[cursor..start].iter().rposition(|&b| b == b'\n') {
                line_start = cursor + at + 1;
            }
            work += start - cursor;
            cursor = start;
            formula.display = starts_line(source, &pieces, line_start, start)
                && rest.blank(source, formula.range.end, &mut work);
        }
    }
    for formula in &mut formulas {
        formula.strips = prefixes(bytes, formula.body.clone(), &pieces);
    }
    formulas.sort_by_key(|f| f.range.start);
    (formulas, work)
}

/// A code block being read: its span, its info string and the span of its text.
struct Block {
    range: Range<usize>,
    info: String,
    text: Option<Range<usize>>,
}

/// The ```` ```math ```` fence: a display formula whose body is its text.
fn fence(block: &Block) -> Option<Formula> {
    let mut words = block.info.split_whitespace();
    if words.next() != Some("math") {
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
    Some(Formula {
        range: block.range.clone(),
        body,
        display: true,
        delimiter: Delimiter::Fence,
        forced,
        strips: Vec::new(),
    })
}

fn forced_language(word: Option<&str>) -> Option<Language> {
    match word {
        Some("typst") => Some(Language::Typst),
        Some("latex") => Some(Language::Latex),
        _ => None,
    }
}

/// The container prefixes inside `body`: at each line start, the run of spaces,
/// tabs and quote markers that the parser did not give as content.
fn prefixes(source: &[u8], body: Range<usize>, pieces: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for p in body.start + 1..body.end {
        if source[p - 1] != b'\n' {
            continue;
        }
        let mut q = p;
        while q < body.end && matches!(source[q], b' ' | b'\t' | b'>') && !in_piece(pieces, q) {
            q += 1;
        }
        if q > p {
            out.push(p..q);
        }
    }
    out
}

/// Whether the content of the line that starts at `line_start` begins at `at`:
/// no text of the line precedes `at` but white space. Container prefixes are
/// not text the parser gave, so they are skipped.
fn starts_line(source: &str, pieces: &[Range<usize>], line_start: usize, at: usize) -> bool {
    let before = pieces.partition_point(|r| r.start < line_start);
    // A piece that began on an earlier line and runs into this one is content.
    if before > 0 && pieces[before - 1].end > line_start {
        return false;
    }
    pieces
        .get(before)
        .is_some_and(|r| r.start <= at && source[r.start..at].chars().all(char::is_whitespace))
}

fn in_piece(pieces: &[Range<usize>], at: usize) -> bool {
    let k = pieces.partition_point(|r| r.start <= at);
    k > 0 && pieces[k - 1].end > at
}

/// Whether only white space follows a position on its line. The answer is
/// kept: the first stop after a position is the stop for every later position
/// up to it, so each line's end is read once however many formulas it holds.
#[derive(Default)]
struct RestOfLine {
    from: usize,
    stop: Option<usize>,
    fresh: bool,
}

impl RestOfLine {
    fn blank(&mut self, source: &str, at: usize, work: &mut usize) -> bool {
        let known = self.fresh
            && at >= self.from
            && match self.stop {
                None => true,
                Some(stop) => at <= stop,
            };
        let stop = if known {
            self.stop
        } else {
            let stop = source[at..]
                .char_indices()
                .find(|&(_, c)| c == '\n' || !c.is_whitespace())
                .map(|(k, _)| at + k);
            *work += stop.unwrap_or(source.len()) - at + 1;
            self.from = at;
            self.stop = stop;
            self.fresh = true;
            stop
        };
        match stop {
            None => true,
            Some(stop) => source.as_bytes()[stop] == b'\n',
        }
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

fn extend(region: &mut Option<Range<usize>>, range: &Range<usize>, start: usize) {
    *region = Some(match region.take() {
        None => start.min(range.start)..range.end,
        Some(prev) => prev.start..range.end.max(prev.end),
    });
}

fn close(region: &mut Option<Range<usize>>, regions: &mut Vec<Range<usize>>) {
    if let Some(region) = region.take() {
        regions.push(region);
    }
}
