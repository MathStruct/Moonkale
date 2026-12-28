//! Rewriting a document's formulas to one pair of delimiters (WP-36, section 3
//! of the specification). Only delimiters change, and line breaks where a
//! display formula has to stand on lines of its own.
//!
//! Every rewrite is checked by reading the result again: the same formulas
//! (text, inline or display, language) in the same Markdown blocks. One that
//! does not pass is left out, so a rewrite never changes what a formula means.
//! What stays as it was:
//!
//! - a ```` ```math latex ```` fence: `$$` has no word for "LaTeX";
//! - a `` $`…`$ `` with a `|` inside a table: there it is code, where `\|`
//!   means `|`, and in a formula it means ‖;
//! - a display formula inside other text of a heading or a table cell, which
//!   has no lines to give it (target `$$`);
//! - whatever would be read differently afterwards, such as `\(x\)` before a
//!   digit, or after a price (`$5`) on the same line.

use crate::{find, Delimiter, Formula, Language};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use std::ops::Range;

/// The delimiters to rewrite to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// `$…$` and `$$…$$`, which Obsidian and Quartz read.
    Dollars,
    /// `\(…\)` and `\[…\]`.
    Backslashes,
}

/// One replacement of the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
}

/// What [`normalise`] would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Normalised {
    /// In source order, disjoint; apply the last first.
    pub changes: Vec<Change>,
    /// Formulas that stay in another form than the target's.
    pub kept: usize,
}

impl Normalised {
    /// `source` with the changes made.
    pub fn apply(&self, source: &str) -> String {
        let mut out = source.to_string();
        for change in self.changes.iter().rev() {
            out.replace_range(change.range.clone(), &change.text);
        }
        out
    }
}

/// The largest document that is rewritten.
const MAX_SOURCE: usize = 4 << 20;
/// The most times the result is read again while looking for the rewrites that
/// do not pass. Beyond it nothing changes, so a second run changes nothing
/// either.
const MAX_CHECKS: usize = 512;

/// The most passes: a rewrite can give a later line another context.
const MAX_PASSES: usize = 4;

/// A rewrite of one formula: line breaks before and after it (with the
/// container prefix) and the new form.
struct Edit {
    range: Range<usize>,
    lead: Option<String>,
    body: String,
    tail: Option<String>,
}

/// How to rewrite `source` to `target`. Running it on the result changes
/// nothing more.
pub fn normalise(source: &str, target: Target) -> Normalised {
    if source.len() > MAX_SOURCE {
        return Normalised::default();
    }
    let mut done = pass(source, target);
    if done.changes.is_empty() {
        return done;
    }
    let mut out = done.apply(source);
    for passes in 1..=MAX_PASSES {
        let more = pass(&out, target);
        if more.changes.is_empty() {
            if passes > 1 {
                done.changes = vec![difference(source, &out)];
            }
            done.kept = more.kept;
            return done;
        }
        out = more.apply(&out);
    }
    Normalised {
        changes: Vec::new(),
        kept: done.kept,
    }
}

/// `old` to `new` as one replacement.
fn difference(old: &str, new: &str) -> Change {
    let start: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let end: usize = old[start..]
        .chars()
        .rev()
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    Change {
        range: start..old.len() - end,
        text: new[start..new.len() - end].to_string(),
    }
}

/// One round of rewrites, checked against `source`.
fn pass(source: &str, target: Target) -> Normalised {
    let formulas = find(source);
    let blocks = blocks(source);
    let mut edits = Vec::new();
    let mut kept = 0;
    for formula in &formulas {
        if in_form(formula, target) {
            continue;
        }
        match edit(source, formula, target, &blocks) {
            Some(edit) => edits.push(edit),
            None => kept += 1,
        }
    }
    let wanted = shape(source);
    let mut search = Search {
        source,
        edits: &edits,
        wanted: &wanted,
        faithful: crate::protect(source).faithful,
        accepted: vec![false; edits.len()],
        checks: 0,
    };
    let mut pending: Vec<usize> = (0..edits.len()).collect();
    // A rewrite can pass once another is made, so the rest is tried again as
    // long as that gets somewhere.
    loop {
        let before = pending.len();
        if !pending.is_empty() {
            search.try_all(&pending);
        }
        pending.retain(|&i| !search.accepted[i]);
        if pending.len() == before || pending.is_empty() {
            break;
        }
    }
    if search.checks > MAX_CHECKS {
        return Normalised {
            changes: Vec::new(),
            kept: kept + edits.len(),
        };
    }
    kept += pending.len();
    let changes = changes(source, &edits, &search.accepted);
    Normalised { changes, kept }
}

/// Whether a formula is written the way `target` writes it.
fn in_form(formula: &Formula, target: Target) -> bool {
    match target {
        Target::Dollars => matches!(
            formula.delimiter,
            Delimiter::Dollar | Delimiter::DoubleDollar
        ),
        Target::Backslashes => matches!(formula.delimiter, Delimiter::Paren | Delimiter::Bracket),
    }
}

/// The accepted edits as replacements. Of two that follow each other with only
/// spaces between, one line break is enough.
fn changes(source: &str, edits: &[Edit], accepted: &[bool]) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    let mut broken_at: Option<usize> = None;
    for (edit, _) in edits.iter().zip(accepted).filter(|(_, a)| **a) {
        let joined = broken_at.is_some_and(|end| {
            end >= edit.range.start || source[end..edit.range.start].trim().is_empty()
        });
        let mut start = edit.range.start;
        if joined {
            start = start.max(out.last().map_or(0, |c| c.range.end));
        }
        let mut text = String::new();
        if let (false, Some(lead)) = (joined, &edit.lead) {
            text.push_str(lead);
        }
        text.push_str(&edit.body);
        if let Some(tail) = &edit.tail {
            text.push_str(tail);
        }
        broken_at = edit.tail.is_some().then_some(edit.range.end);
        out.push(Change {
            range: start..edit.range.end,
            text,
        });
    }
    out
}

struct Search<'a> {
    source: &'a str,
    edits: &'a [Edit],
    wanted: &'a Shape,
    /// The source survives the rich view (`protect`), so the result has to.
    faithful: bool,
    accepted: Vec<bool>,
    checks: usize,
}

impl Search<'_> {
    /// Accept as many of `group` as pass, halving what does not.
    fn try_all(&mut self, group: &[usize]) {
        if self.checks > MAX_CHECKS {
            return;
        }
        for &i in group {
            self.accepted[i] = true;
        }
        self.checks += 1;
        let made = Normalised {
            changes: changes(self.source, self.edits, &self.accepted),
            kept: 0,
        }
        .apply(self.source);
        // The rich view must still be able to write the result back.
        if shape(&made) == *self.wanted && (!self.faithful || crate::protect(&made).faithful) {
            return;
        }
        for &i in group {
            self.accepted[i] = false;
        }
        if group.len() > 1 {
            let (a, b) = group.split_at(group.len() / 2);
            // The last first.
            self.try_all(b);
            self.try_all(a);
        }
    }
}

/// What a rewrite must not change.
#[derive(PartialEq)]
struct Shape {
    /// Each formula's text, display, language and the blocks it stands in.
    formulas: Vec<(String, bool, Option<Language>, Vec<Block>)>,
    /// The Markdown blocks but paragraphs and formula fences.
    blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Heading,
    Quote,
    Code,
    Html,
    List,
    Item,
    Table,
    Row,
    Cell,
    Metadata,
    Rule,
}

fn shape(source: &str) -> Shape {
    let blocks = blocks(source);
    let formulas = find(source)
        .iter()
        .map(|f| {
            let text = f.text(source);
            let lines: Vec<&str> = text.trim().lines().map(str::trim).collect();
            let around = blocks
                .iter()
                .filter(|(_, r)| r.start <= f.range.start && f.range.start < r.end)
                .map(|(b, _)| *b)
                // A math fence is the formula itself.
                .collect();
            (lines.join("\n"), f.display, f.forced, around)
        })
        .collect();
    Shape {
        formulas,
        blocks: blocks.into_iter().map(|(b, _)| b).collect(),
    }
}

fn blocks(source: &str) -> Vec<(Block, Range<usize>)> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS;
    crate::guard::guard(|| {
        Parser::new_ext(source, options)
            .into_offset_iter()
            .filter_map(|(event, range)| {
                let block = match event {
                    Event::Start(Tag::Heading { .. }) => Block::Heading,
                    Event::Start(Tag::BlockQuote(_)) => Block::Quote,
                    Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                        if info.split_whitespace().next() == Some("math") =>
                    {
                        return None;
                    }
                    Event::Start(Tag::CodeBlock(_)) => Block::Code,
                    Event::Start(Tag::HtmlBlock) => Block::Html,
                    Event::Start(Tag::List(_)) => Block::List,
                    Event::Start(Tag::Item) => Block::Item,
                    Event::Start(Tag::Table(_)) => Block::Table,
                    Event::Start(Tag::TableHead | Tag::TableRow) => Block::Row,
                    Event::Start(Tag::TableCell) => Block::Cell,
                    Event::Start(Tag::MetadataBlock(_)) => Block::Metadata,
                    Event::Rule => Block::Rule,
                    _ => return None,
                };
                Some((block, range))
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The rewrite of one formula, or `None` when it stays.
fn edit(
    source: &str,
    formula: &Formula,
    target: Target,
    blocks: &[(Block, Range<usize>)],
) -> Option<Edit> {
    let inside = |kind: Block| {
        blocks.iter().any(|(b, r)| {
            *b == kind && r.start <= formula.range.start && formula.range.end <= r.end
        })
    };
    let end = formula.range.start + source[formula.range.clone()].trim_end().len();
    let range = formula.range.start..end;
    let inner: String = match formula.delimiter {
        Delimiter::Dollar => source[range.start + 1..range.end - 1].into(),
        Delimiter::DoubleDollar | Delimiter::Paren | Delimiter::Bracket => {
            source[range.start + 2..range.end - 2].into()
        }
        Delimiter::EscapedParen | Delimiter::EscapedBracket => {
            source[range.start + 3..range.end - 3].into()
        }
        Delimiter::Backtick | Delimiter::Fence => {
            if formula.delimiter == Delimiter::Fence && formula.forced == Some(Language::Latex) {
                return None;
            }
            let body = source[formula.body.clone()].trim_end();
            if formula.delimiter == Delimiter::Backtick
                && body.contains('|')
                && inside(Block::Table)
            {
                return None;
            }
            match formula.forced {
                // A fence's marker goes with the opening delimiter below.
                Some(Language::Typst) if formula.delimiter == Delimiter::Backtick => {
                    format!("typst {body}")
                }
                _ => body.into(),
            }
        }
        Delimiter::Environment => source[range.clone()].into(),
    };
    if inner.trim().is_empty() {
        return None;
    }
    let display = formula.display;
    let (open, close) = match (target, display) {
        (Target::Dollars, false) => ("$", "$"),
        (Target::Dollars, true) => ("$$", "$$"),
        (Target::Backslashes, false) => ("\\(", "\\)"),
        (Target::Backslashes, true) => ("\\[", "\\]"),
    };
    let line_start = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let before = &source[line_start..range.start];
    let line_end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |at| range.end + at);
    let after = &source[range.end..line_end];
    // What a further line of the same block starts with.
    let container: String = before
        .chars()
        .take_while(|&c| matches!(c, ' ' | '\t' | '>'))
        .collect();
    let marker = list_marker(&before[container.len()..]);
    let starts = container.len() + marker == before.len();
    let prefix = format!("{container}{}", " ".repeat(marker));
    // Fences and environments hold their formula on lines of its own.
    let own_lines = matches!(formula.delimiter, Delimiter::Fence | Delimiter::Environment);
    let headed = inside(Block::Heading) || inside(Block::Table);
    let body = if !display {
        // A line cannot hold the break, and the spaces mean nothing.
        let trimmed = inner.trim();
        if trimmed.contains('\n') || odd_backslashes(trimmed) {
            return None;
        }
        format!("{open}{trimmed}{close}")
    } else if target == Target::Dollars && !headed {
        // On one line, Markdown's math reads `$$x$$` as inline.
        dollar_block(&inner, formula.forced, &prefix)
    } else if own_lines && !headed {
        let marker = match formula.forced {
            Some(Language::Typst) => "typst",
            _ => "",
        };
        let inner = inner.trim();
        format!("{open}{marker}\n{prefix}{inner}\n{prefix}{close}")
    } else if own_lines {
        if inner.trim().contains('\n') {
            return None;
        }
        format!("{open}{}{close}", inner.trim())
    } else {
        format!("{open}{inner}{close}")
    };
    let mut edit = Edit {
        range: range.clone(),
        lead: None,
        body,
        tail: None,
    };
    // `$$` is display only on lines of its own.
    if display && target == Target::Dollars {
        let text_before = !starts;
        let text_after = !after.trim().is_empty();
        if (text_before || text_after) && (inside(Block::Heading) || inside(Block::Table)) {
            return None;
        }
        if text_before {
            edit.range.start = line_start + before.trim_end().len();
            edit.lead = Some(format!("\n{prefix}"));
        }
        if text_after {
            edit.range.end = range.end + (after.len() - after.trim_start().len());
            edit.tail = Some(format!("\n{prefix}"));
        }
    }
    Some(edit)
}

/// `$$`, the formula and `$$` on lines of their own, keeping the lines it has.
fn dollar_block(inner: &str, forced: Option<Language>, prefix: &str) -> String {
    // A fence holds its marker apart from its text; elsewhere it is in it.
    let (written, rest) = crate::split_marker(inner);
    let marker = match written.or(forced) {
        Some(Language::Typst) => "typst",
        _ => "",
    };
    let mut out = format!("$${marker}");
    let start = rest.trim_start_matches([' ', '\t']);
    if start.starts_with(['\n', '\r']) {
        out.push_str(start);
    } else {
        out.push('\n');
        out.push_str(prefix);
        out.push_str(start);
    }
    // Is the last line only the prefix of the closing delimiter's line?
    let last = out.rfind('\n').map_or("", |at| &out[at + 1..]);
    if !last.trim_matches([' ', '\t', '>']).is_empty() {
        out.truncate(out.trim_end_matches([' ', '\t']).len());
        out.push('\n');
        out.push_str(prefix);
    }
    out.push_str("$$");
    out
}

/// The length of the list marker (with its task box and spaces) that `text`
/// starts with, or 0.
fn list_marker(text: &str) -> usize {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = if digits > 0 {
        text[digits..].strip_prefix(['.', ')'])
    } else {
        text.strip_prefix(['-', '*', '+'])
    };
    let Some(after) = after.filter(|a| a.starts_with([' ', '\t'])) else {
        return 0;
    };
    let rest = after.trim_start();
    let rest = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .find_map(|b| rest.strip_prefix(b))
        .map_or(rest, str::trim_start);
    text.len() - rest.len()
}

/// Whether a closing delimiter after `text` would be escaped by it.
fn odd_backslashes(text: &str) -> bool {
    text.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, target: Target) -> (String, usize) {
        let done = normalise(source, target);
        let out = done.apply(source);
        let again = normalise(&out, target);
        assert_eq!(again.changes, vec![], "not a fixed point: {out:?}");
        assert!(shape(&out) == shape(source), "{source:?} -> {out:?}");
        assert!(crate::protect(&out).faithful, "the view loses it: {out:?}");
        (out, done.kept)
    }

    fn dollars(source: &str) -> String {
        let (out, kept) = run(source, Target::Dollars);
        assert_eq!(kept, 0, "{source:?} -> {out:?}");
        out
    }

    fn kept(source: &str) {
        let (out, kept) = run(source, Target::Dollars);
        assert_eq!(out, source);
        assert_eq!(kept, 1, "{source:?}");
    }

    #[test]
    fn every_form_becomes_dollars() {
        for (source, wanted) in [
            (r"a \(x\) b", "a $x$ b"),
            (r"a \\(x\\) b", "a $x$ b"),
            (r"a \( x \) b", "a $x$ b"),
            ("a $`x`$ b", "a $x$ b"),
            (r"\[x\]", "$$\nx\n$$"),
            (r"\[typst x\]", "$$typst\nx\n$$"),
            (r"\\[x\\]", "$$\nx\n$$"),
            ("\\[\nx\n\\]", "$$\nx\n$$"),
            ("```math\nx\n```\n", "$$\nx\n$$\n"),
            ("```math typst\nx\n```", "$$typst\nx\n$$"),
            (r"\(typst x\)", "$typst x$"),
            (
                "\\begin{align}\na &= b \\\\\n\\end{align}",
                "$$\n\\begin{align}\na &= b \\\\\n\\end{align}\n$$",
            ),
        ] {
            assert_eq!(dollars(source), wanted, "{source:?}");
        }
    }

    #[test]
    fn a_display_formula_gets_lines_of_its_own() {
        assert_eq!(dollars(r"see \[x\] here"), "see\n$$\nx\n$$\nhere");
        assert_eq!(dollars(r"\[a\] \[b\]"), "$$\na\n$$\n$$\nb\n$$");
        assert_eq!(dollars(r"- see \[x\]"), "- see\n  $$\n  x\n  $$");
        assert_eq!(dollars(r"- \[x\]"), "- $$\n  x\n  $$");
        assert_eq!(
            dollars(r"> see \[x\] here"),
            "> see\n> $$\n> x\n> $$\n> here"
        );
    }

    #[test]
    fn containers_keep_their_prefixes() {
        assert_eq!(dollars("> \\[\n> x\n> \\]"), "> $$\n> x\n> $$");
        assert_eq!(
            dollars("> ```math\n> a\n> b\n> ```\n"),
            "> $$\n> a\n> b\n> $$\n"
        );
        assert_eq!(dollars("- ```math\n  a\n  ```"), "- $$\n  a\n  $$");
    }

    #[test]
    fn what_would_change_the_meaning_stays() {
        kept("```math latex\nx\n```");
        kept(r"\(x\)2");
        kept(r"costs $5 and \(x\)");
        kept("# a \\[x\\] b");
        kept("| a \\[x\\] b |\n|---|");
        kept("| $`a\\|b`$ |\n|---|");
        // A line of the formula would become a list.
        kept("```math\na\n- b\n```");
        // A blank line would end the paragraph.
        kept("```math\na\n\nb\n```");
    }

    #[test]
    fn tables_keep_their_pipes() {
        assert_eq!(dollars("| \\(a\\|b\\) |\n|---|"), "| $a\\|b$ |\n|---|");
    }

    #[test]
    fn one_bad_formula_does_not_hold_back_the_others() {
        let (out, kept) = run(r"\(a\) \(b\)2 \(c\)", Target::Dollars);
        assert_eq!(out, r"$a$ \(b\)2 $c$");
        assert_eq!(kept, 1);
    }

    #[test]
    fn code_and_prose_are_untouched() {
        let source = "`\\(x\\)` costs $5 and $10\n\n```\n\\[y\\]\n```\n\n$z$ $$w$$\n";
        assert_eq!(dollars(source), source);
    }

    #[test]
    fn the_other_target_is_backslashes() {
        for (source, wanted) in [
            ("a $x$ b", r"a \(x\) b"),
            ("$$x$$", r"\[x\]"),
            ("$$\nx\n$$", "\\[\nx\n\\]"),
            ("a $$x$$ b", r"a \(x\) b"),
            (r"a \\(x\\)", r"a \(x\)"),
            ("```math\nx\n```", "\\[\nx\n\\]"),
        ] {
            let (out, kept) = run(source, Target::Backslashes);
            assert_eq!((out.as_str(), kept), (wanted, 0), "{source:?}");
        }
    }

    /// Every run of up to three fragments, in both directions: nothing is
    /// read differently, a second run changes nothing and the view keeps it.
    #[test]
    fn combinations_of_fragments_hold_the_rules() {
        const FRAGMENTS: [&str; 24] = [
            r"\(a\)",
            r"\[b\]",
            r"\(c\)",
            "$d$",
            "$$e$$",
            "$`f`$",
            "\\begin{align}x\\end{align}",
            "\n```math\nm\n```\n",
            "$5",
            "2",
            " ",
            "\n",
            "\n\n",
            "- ",
            "> ",
            "# ",
            "| ",
            "`",
            "text",
            "**",
            "\\",
            "$",
            "===",
            "1. ",
        ];
        for a in FRAGMENTS {
            for b in FRAGMENTS {
                for c in FRAGMENTS {
                    let source = format!("{a}{b}{c}");
                    for target in [Target::Dollars, Target::Backslashes] {
                        let done = normalise(&source, target);
                        let out = done.apply(&source);
                        assert!(shape(&out) == shape(&source), "{source:?} -> {out:?}");
                        assert_eq!(
                            normalise(&out, target).changes,
                            vec![],
                            "{source:?} -> {out:?}"
                        );
                        if crate::protect(&source).faithful {
                            assert!(crate::protect(&out).faithful, "{source:?} -> {out:?}");
                        }
                    }
                }
            }
        }
    }

    /// Longer runs, picked at random from a fixed seed. `MATH_STRESS` sets
    /// how many.
    #[test]
    fn random_runs_reach_a_fixed_point() {
        const FRAGMENTS: [&str; 36] = [
            r"\(a\)",
            r"\[b\]",
            r"\\(c\\)",
            r"\\[",
            r"\]",
            r"\(",
            r"\)",
            "$d$",
            "$$",
            "$`f`$",
            r"\begin{align}",
            r"\end{align}",
            "\n```math\nm\n```\n",
            "```math typst\n",
            "```\n",
            "$5",
            "2",
            " ",
            "\n",
            "\n\n",
            "- ",
            "> ",
            "# ",
            "|",
            "`",
            "x",
            "**",
            "\\",
            "$",
            "===",
            "1. ",
            "typst ",
            "    ",
            "---\n",
            r"\[typst y\]",
            r"\[z ",
        ];
        let runs = std::env::var("MATH_STRESS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(3000);
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for _ in 0..runs {
            let source: String = (0..1 + next(12))
                .map(|_| FRAGMENTS[next(FRAGMENTS.len())])
                .collect();
            for target in [Target::Dollars, Target::Backslashes] {
                let out = normalise(&source, target).apply(&source);
                assert!(shape(&out) == shape(&source), "{source:?} -> {out:?}");
                assert_eq!(
                    normalise(&out, target).changes,
                    vec![],
                    "{source:?} -> {out:?}"
                );
                if crate::protect(&source).faithful {
                    assert!(crate::protect(&out).faithful, "{source:?} -> {out:?}");
                }
            }
        }
    }
}
