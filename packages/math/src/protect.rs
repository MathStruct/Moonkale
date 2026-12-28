//! Keeping formulas byte for byte through an editor that reads Markdown and
//! writes it again (WP-36, P-249). The rich editor knows `$…$`, `$$` blocks
//! and ```` ```math ```` fences; in every other form it takes backslashes for
//! escapes and delimiters for text, so a save rewrote `\(x\)` as `(x)`.
//!
//! [`protect`] puts each such formula into code, where nothing is read, marked
//! with an invisible character; [`restore`] takes it out again. Both work on
//! the text alone, so what the writer changes inside the code is kept too.
//!
//! - A formula inside a line becomes a code span holding its source as written,
//!   line ends shown as `␤`. Where its backticks would touch another span's
//!   (`\(a\)\(b\)`), an invisible separator stands between them (P-250).
//! - A display formula on lines of its own becomes a ```` ```math-raw ````
//!   block holding its source without the container prefixes, which [`restore`]
//!   takes from the closing fence's line.
//! - An image's alt text is plain text to the editor, which holds no code. In
//!   an alt text with a formula, the ASCII punctuation is shown to the editor
//!   as private-use characters (U+10F000 + the byte); the view shows them as
//!   what they stand for.

use crate::{find, Delimiter, Formula};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// First character of everything [`protect`] wrapped.
pub const MARK: char = '\u{2063}';
/// Keeps `\[\[` from reading as the editor's escaped wiki-link brackets.
const JOINT: char = '\u{2060}';
/// Keeps the backticks of a code span [`protect`] made apart from a
/// neighbour's, which Markdown would read as one longer run (P-250).
const SEPARATOR: &str = "\u{2063}\u{2060}";
/// A line end inside a code span.
const NEWLINE: char = '\u{2424}';
/// Added to an ASCII punctuation byte of an alt text with a formula.
const ALT: u32 = 0x10F000;
/// The language of a protected block.
pub const BLOCK_LANGUAGE: &str = "math-raw";

/// A document ready for the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Protected {
    pub text: String,
    /// [`restore`] gives the source back. When not, the editor must not write
    /// its text over the source.
    pub faithful: bool,
}

/// Wrap every formula of `source` that the editor would rewrite.
pub fn protect(source: &str) -> Protected {
    // The editor works with `\n` line ends and writes them.
    let source: &str = &source.replace("\r\n", "\n");
    let mut lost = false;
    let formulas = find(source);
    let images = images(source);
    let fence = "`".repeat(longest_run(source, '`').max(2) + 1);
    let tick = "`".repeat(longest_run(source, '`') + 1);
    let mut text = String::with_capacity(source.len());
    let mut at = 0;
    for formula in &formulas {
        let image = images.partition_point(|r| r.end <= formula.range.start);
        let in_image = images
            .get(image)
            .is_some_and(|r| r.start <= formula.range.start);
        // Already encoded with the rest of its alt text.
        if formula.range.start < at {
            continue;
        }
        if in_image {
            match alt(source, &images[image]) {
                Some(alt) if alt.end >= formula.range.end => {
                    text.push_str(&source[at..alt.start]);
                    text.extend(source[alt.clone()].chars().map(encode));
                    at = alt.end;
                }
                _ => lost = true,
            }
            continue;
        }
        if canonical(source, formula) {
            continue;
        }
        let range = trimmed(source, formula.range.clone());
        let raw = &source[range.clone()];
        if let Some(prefix) = own_lines(source, formula, &range) {
            let body = strip_prefix(raw, prefix);
            text.push_str(&source[at..range.start]);
            text.push_str(&format!("{fence}{BLOCK_LANGUAGE}\n{prefix}{MARK}"));
            for (n, line) in joined(&body).split('\n').enumerate() {
                if n > 0 {
                    text.push('\n');
                    text.push_str(prefix);
                }
                text.push_str(line);
            }
            text.push_str(&format!("\n{prefix}{fence}"));
        } else {
            let line: String = joined(raw).replace('\n', &NEWLINE.to_string());
            text.push_str(&source[at..range.start]);
            let pad = if line.starts_with('`') || line.ends_with('`') {
                " "
            } else {
                ""
            };
            if text.ends_with('`') {
                text.push_str(SEPARATOR);
            }
            text.push_str(&format!("{tick}{pad}{MARK}{line}{pad}{tick}"));
            if source[range.end..].starts_with('`') {
                text.push_str(SEPARATOR);
            }
        }
        at = range.end;
    }
    text.push_str(&source[at..]);
    let faithful = !lost && restore(&text) == source;
    Protected { text, faithful }
}

/// Take every wrapped formula out of its code again.
pub fn restore(view: &str) -> String {
    if !view.contains(MARK) {
        return view.chars().map(decode).collect();
    }
    // `(range to replace, what stands there)`, in order.
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut table = false;
    let mut block: Option<(Range<usize>, String)> = None;
    let parsed = crate::guard::guard(|| {
        for (event, range) in Parser::new_ext(view, options()).into_offset_iter() {
            match event {
                Event::Start(Tag::Table(_)) => table = true,
                Event::End(TagEnd::Table) => table = false,
                Event::Code(code) => {
                    if let Some(raw) = code.strip_prefix(MARK) {
                        let mut raw = unmarked(&unjoined(&raw.replace(NEWLINE, "\n")));
                        if table {
                            raw = raw.replace('|', "\\|");
                        }
                        edits.push((range, raw));
                    }
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                    if &*info == BLOCK_LANGUAGE =>
                {
                    block = Some((range, String::new()));
                }
                Event::Text(text) => {
                    if let Some((_, content)) = block.as_mut() {
                        content.push_str(&text);
                    }
                }
                Event::End(TagEnd::CodeBlock) => {
                    let Some((range, content)) = block.take() else {
                        continue;
                    };
                    let Some(raw) = content.strip_prefix(MARK) else {
                        continue;
                    };
                    let raw = raw.strip_suffix('\n').unwrap_or(raw);
                    let range = trimmed(view, range);
                    let prefix = closing_prefix(view, &range);
                    edits.push((range, unjoined(raw).replace('\n', &format!("\n{prefix}"))));
                }
                _ => {}
            }
        }
    });
    if parsed.is_none() {
        return view.to_string();
    }
    let mut out = String::with_capacity(view.len());
    let mut at = 0;
    for (range, raw) in edits {
        let gap = &view[at..range.start];
        // What is left of a separator goes with it (the editor lets one of
        // its two characters be deleted).
        if at == 0 || !gap.chars().all(|c| c == MARK || c == JOINT) {
            out.push_str(gap);
        }
        out.push_str(&raw);
        at = range.end;
    }
    out.push_str(&view[at..]);
    out.replace(SEPARATOR, "").chars().map(decode).collect()
}

/// Without the marks of further formulas: deleting the separator between two
/// code spans makes the editor join them into one.
fn unmarked(raw: &str) -> String {
    raw.replace("\u{2063}\\", "\\")
        .replace("\u{2063}$", "$")
}

/// The alt text of the inline image at `image`, as written.
fn alt(source: &str, image: &Range<usize>) -> Option<Range<usize>> {
    let start = image.start + 2;
    let end = crate::guard::guard(|| {
        Parser::new_ext(&source[image.clone()], options())
            .into_offset_iter()
            .skip_while(|(event, _)| !matches!(event, Event::Start(Tag::Image { .. })))
            .skip(1)
            .take_while(|(event, _)| !matches!(event, Event::End(TagEnd::Image)))
            .map(|(_, range)| image.start + range.end)
            .max()
    })??;
    (end >= start && source[end..].starts_with("](")).then_some(start..end)
}

fn encode(c: char) -> char {
    if c.is_ascii_punctuation() {
        char::from_u32(ALT + u32::from(c)).unwrap_or(c)
    } else {
        c
    }
}

fn decode(c: char) -> char {
    u32::from(c)
        .checked_sub(ALT)
        .and_then(|byte| u8::try_from(byte).ok())
        .filter(u8::is_ascii_punctuation)
        .map_or(c, char::from)
}

/// The spans of the images of `source`, in order, without nesting.
fn images(source: &str) -> Vec<Range<usize>> {
    crate::guard::guard(|| {
        let mut spans: Vec<Range<usize>> = Vec::new();
        for (event, range) in Parser::new_ext(source, options()).into_offset_iter() {
            if matches!(event, Event::Start(Tag::Image { .. }))
                && spans.last().is_none_or(|last| last.end <= range.start)
            {
                spans.push(range);
            }
        }
        spans
    })
    .unwrap_or_default()
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

/// The formula source held by a code span or `math-raw` block of [`protect`]
/// (the text inside the code).
pub fn unwrap_code(content: &str) -> String {
    let raw = content.strip_prefix(MARK).unwrap_or(content);
    unjoined(&raw.replace(NEWLINE, "\n"))
}

/// Whether the editor writes this form back as it stands.
fn canonical(source: &str, formula: &Formula) -> bool {
    if formula.forced.is_some() {
        return false;
    }
    let raw = &source[trimmed(source, formula.range.clone())];
    let text = formula.text(source);
    match formula.delimiter {
        Delimiter::Dollar => !raw.contains(['`', '\n']),
        Delimiter::DoubleDollar => {
            formula.display
                && raw.starts_with("$$\n")
                && raw.ends_with("$$")
                && text.ends_with('\n')
        }
        Delimiter::Fence => {
            raw.starts_with("```math\n") && raw.ends_with("```") && !raw.ends_with("````")
        }
        _ => false,
    }
}

/// The range without the line end a block's span may hold.
fn trimmed(source: &str, range: Range<usize>) -> Range<usize> {
    let kept = source[range.clone()].trim_end_matches(['\n', '\r']).len();
    range.start..range.start + kept
}

/// The container prefix of a display formula that stands on lines of its own,
/// between blank lines: the only place a block can take its place.
fn own_lines<'a>(source: &'a str, formula: &Formula, range: &Range<usize>) -> Option<&'a str> {
    if !formula.display {
        return None;
    }
    let start = source[..range.start].rfind('\n').map_or(0, |n| n + 1);
    let prefix = &source[start..range.start];
    let plain = prefix.bytes().all(|b| matches!(b, b' ' | b'\t' | b'>'));
    let blank = |line: &str| {
        line.bytes()
            .all(|b| matches!(b, b' ' | b'\t' | b'>' | b'\r'))
    };
    let before = start == 0 || blank(source[..start - 1].rsplit('\n').next().unwrap_or(""));
    let mut after = source[range.end..].splitn(3, '\n');
    let rest = after.next().is_none_or(str::is_empty);
    let next = after.next().is_none_or(blank);
    let inside = source[range.clone()]
        .split('\n')
        .skip(1)
        .all(|line| line.starts_with(prefix));
    (plain && before && rest && next && inside).then_some(prefix)
}

fn strip_prefix(raw: &str, prefix: &str) -> String {
    raw.split('\n')
        .enumerate()
        .map(|(n, line)| match n {
            0 => line,
            _ => line.strip_prefix(prefix).unwrap_or(line),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What stands before the closing fence on its line.
fn closing_prefix<'a>(view: &'a str, range: &Range<usize>) -> &'a str {
    let block = &view[range.clone()];
    let line = block.rfind('\n').map_or(0, |n| n + 1);
    let fence = block[line..].find(['`', '~']).unwrap_or(0);
    &block[line..line + fence]
}

fn joined(raw: &str) -> String {
    raw.replace(r"\[\[", "\\[\u{2060}\\[")
        .replace(r"\]\]", "\\]\u{2060}\\]")
}

fn unjoined(raw: &str) -> String {
    raw.replace(JOINT, "")
}

fn longest_run(source: &str, of: char) -> usize {
    let mut best = 0;
    let mut run = 0;
    for c in source.chars() {
        run = if c == of { run + 1 } else { 0 };
        best = best.max(run);
    }
    // Longer runs than this are not formulas' neighbours; the faithful check
    // catches what follows from the cap.
    best.min(64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every form of the specification, and containers.
    pub(super) const FORMS: &str = concat!(
        "# Forms\n\n",
        "Paren \\(a\\,b\\) and escaped \\\\(c\\_d\\\\) and ticked $`e_f`$ and $g$.\n\n",
        "\\[\n\\frac{1}{2} \\\\\n\\]\n\n",
        "\\\\[\nh\n\\\\]\n\n",
        "\\begin{align}\na &= b \\\\\nc &= d\n\\end{align}\n\n",
        "Inline \\[ i \\] display and $$j$$ here.\n\n",
        "$$k$$\n\n",
        "$$\nl\n$$\n\n",
        "$$typst\nm\n$$\n\n",
        "```math\nn\n```\n\n",
        "```math typst\no\n```\n\n",
        "~~~math\np\n~~~\n\n",
        "> quoted \\(q\\)\n>\n> \\[\n> r\n> \\]\n\n",
        "- item \\(s\\)\n\n  \\[\n  t\n  \\]\n\n",
        "| u | v |\n|---|---|\n| $`a\\|b`$ | \\(w\\) |\n\n",
        "Mid line \\[\nx\n\\] stays.\n\n",
        "Links \\(\\[\\[z\\]\\]\\).\n\n",
        "Touching \\(a\\)\\(b\\)\\(c\\) and `d`\\(e\\)`f` and $`g`$\\(h\\)$i$.\n\n",
        "| \\(j\\)\\(k\\) |\n|---|\n| \\[l\\]\\[m\\] |\n",
    );

    #[test]
    fn every_form_is_wrapped_and_comes_back() {
        let protected = protect(FORMS);
        assert!(protected.faithful, "{}", restore(&protected.text));
        // Outside code, nothing is left that the editor would take for an escape.
        for formula in find(&protected.text) {
            let kept = canonical(&protected.text, &formula);
            assert!(kept, "{formula:?}");
        }
        assert!(protected.text.contains("and $g$."), "{}", protected.text);
        assert!(protected.text.contains("$$\nl\n$$"));
        assert!(protected.text.contains("```math\nn\n```"));
    }

    #[test]
    fn an_edit_inside_the_code_is_kept() {
        let protected = protect("a \\(x\\)\n\n\\[\ny\n\\]\n");
        let edited = protected.text.replace('x', "x+1").replace('y', "y+2");
        assert_eq!(restore(&edited), "a \\(x+1\\)\n\n\\[\ny+2\n\\]\n");
    }

    #[test]
    fn touching_formulas_survive_the_editor_joining_them() {
        let source = "\\(a\\)\\(b\\) and `c`\\(d\\)\n";
        let protected = protect(source);
        assert!(protected.faithful, "{}", restore(&protected.text));
        // One or both characters of a separator deleted.
        for left in [String::from(MARK), String::from(JOINT), String::new()] {
            let view = protected.text.replacen(SEPARATOR, &left, 1);
            assert_ne!(view, protected.text);
            // Where no backticks merge, the separator is not needed.
            if !left.is_empty() {
                assert_eq!(restore(&view), source);
            }
        }
        // Without any, the two spans are read as one.
        let joined = format!("``{MARK}\\(a\\){MARK}\\(b\\)``\n");
        assert_eq!(restore(&joined), "\\(a\\)\\(b\\)\n");
    }

    #[test]
    fn a_block_takes_the_prefix_the_editor_gives_it() {
        // The editor writes its own quote markers and list indentation.
        let protected = protect("- a\n\n  \\[\n  b\n  \\]\n");
        let rewritten = protected
            .text
            .replace("- a", "*  a")
            .replace("\n  ", "\n   ");
        assert_eq!(restore(&rewritten), "*  a\n\n   \\[\n   b\n   \\]\n");
    }

    #[test]
    fn what_cannot_be_kept_is_said() {
        // A reference image has no alt text the view could give back.
        assert!(!protect("![alt \\(m\\)][r]\n\n[r]: p.png\n").faithful);
        let crlf = protect("a \\(b\\)\r\n\r\n\\[\r\nc\r\n\\]\r\n");
        assert!(crlf.faithful);
        assert_eq!(restore(&crlf.text), "a \\(b\\)\n\n\\[\nc\n\\]\n");
    }

    #[test]
    fn an_alt_text_with_a_formula_is_hidden_from_the_parser() {
        let source = "![a $m$ and \\(n_1\\) *b*](p.png \"t\") and [![\\[o\\]](q.png)](r)\n";
        let protected = protect(source);
        assert!(protected.faithful, "{}", restore(&protected.text));
        assert!(
            !protected.text.contains(['$', '\\', '*']),
            "{}",
            protected.text
        );
        assert!(find(&protected.text).is_empty(), "{}", protected.text);
        assert_eq!(restore(&protected.text), source);
        // Other alt texts are left as they are.
        assert_eq!(protect("![*a*](p.png)\n").text, "![*a*](p.png)\n");
    }

    #[test]
    fn text_without_wrapped_formulas_is_untouched() {
        for text in ["$a$ `\\(b\\)` \\(open\n", "```\n\\(c\\)\n```\n", "plain\n"] {
            assert_eq!(protect(text).text, text);
            assert!(protect(text).faithful);
        }
    }
}
