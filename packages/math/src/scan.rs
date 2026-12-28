//! The delimiter scan over one prose region.
//!
//! The region's bytes are the source with code spans and other masked bytes
//! set to zero, so no delimiter can be found in them. Offsets are relative to
//! the region; `source` is the region's original text, used for bodies and
//! language markers.
//!
//! Work is linear in the region. Escapes are read as tokens from the region's
//! start (a backslash takes the byte after it), so each byte's parity is fixed
//! once. Every closer kind is searched through a `Search`, which remembers the
//! last answer: the scan's starts only move forward, so each byte is looked at
//! once per kind, however many openers there are.

use crate::{Delimiter, Formula, Language, MAX_BODY};
use std::collections::HashMap;
use std::ops::Range;

/// A formula found in a region, with offsets relative to the region.
#[derive(Debug)]
pub(crate) struct Found {
    range: Range<usize>,
    body: Range<usize>,
    display: bool,
    delimiter: Delimiter,
    forced: Option<Language>,
}

impl Found {
    /// The formula with its offsets moved to the document's.
    pub(crate) fn shifted(self, base: usize) -> Formula {
        Formula {
            range: self.range.start + base..self.range.end + base,
            body: self.body.start + base..self.body.end + base,
            display: self.display,
            delimiter: self.delimiter,
            forced: self.forced,
            strips: Vec::new(),
        }
    }
}

/// The bare environments that are display math: every environment KaTeX
/// declares with `type: "array"` (`packages/ext-api/assets/katex-renderer.js`).
/// A starred name (`align*`) is read as its base name, so the `*` forms are
/// not listed here.
const ENVIRONMENTS: [&str; 23] = [
    "align",
    "aligned",
    "alignedat",
    "alignat",
    "array",
    "Bmatrix",
    "bmatrix",
    "CD",
    "cases",
    "darray",
    "dcases",
    "drcases",
    "equation",
    "gather",
    "gathered",
    "matrix",
    "pmatrix",
    "rcases",
    "smallmatrix",
    "split",
    "subarray",
    "vmatrix",
    "Vmatrix",
];

/// Scans one region. Returns the formulas and the work done (the bytes and
/// loop steps looked at), which the tests use to check linearity.
pub(crate) fn scan(buf: &[u8], source: &[u8], codes: Vec<Range<usize>>) -> (Vec<Found>, usize) {
    let mut scanner = Scanner {
        buf,
        source,
        tok: tokens(buf),
        codes,
        steps: 0,
        dollar: Search::default(),
        double: Search::default(),
        newline: Search::default(),
        paren: Search::default(),
        bracket: Search::default(),
        escaped_paren: Search::default(),
        escaped_bracket: Search::default(),
        environments: HashMap::new(),
    };
    let found = scanner.run();
    let work = scanner.steps
        + scanner.dollar.steps
        + scanner.double.steps
        + scanner.newline.steps
        + scanner.paren.steps
        + scanner.bracket.steps
        + scanner.escaped_paren.steps
        + scanner.escaped_bracket.steps
        + scanner
            .environments
            .values()
            .map(|s| s.steps)
            .sum::<usize>();
    (found, work)
}

/// Token starts: a backslash takes the byte after it, anything else one byte.
/// A position is a token start when the scan reaches it.
fn tokens(buf: &[u8]) -> Vec<bool> {
    let mut is = vec![false; buf.len()];
    let mut i = 0;
    while i < buf.len() {
        is[i] = true;
        i += if buf[i] == b'\\' && i + 1 < buf.len() {
            2
        } else {
            1
        };
    }
    is
}

/// The last answer of one search: the first position at or after `from`
/// where the test held (or none, when the search reached the end).
#[derive(Default)]
struct Search {
    from: usize,
    hit: Option<usize>,
    fresh: bool,
    steps: usize,
}

impl Search {
    fn find(&mut self, from: usize, len: usize, ok: impl Fn(usize) -> bool) -> Option<usize> {
        if self.fresh && from >= self.from {
            match self.hit {
                None => return None,
                Some(hit) if hit >= from => return Some(hit),
                Some(_) => {}
            }
        }
        let mut hit = None;
        let mut j = from;
        while j < len {
            self.steps += 1;
            if ok(j) {
                hit = Some(j);
                break;
            }
            j += 1;
        }
        self.from = from;
        self.hit = hit;
        self.fresh = true;
        hit
    }
}

#[derive(Clone, Copy)]
enum Pair {
    Paren,
    Bracket,
    EscapedParen,
    EscapedBracket,
}

impl Pair {
    fn close(self) -> &'static [u8] {
        match self {
            Pair::Paren => b"\\)",
            Pair::Bracket => b"\\]",
            Pair::EscapedParen => b"\\\\)",
            Pair::EscapedBracket => b"\\\\]",
        }
    }

    /// Display pairs may span lines inside their block.
    fn multi(self) -> bool {
        matches!(self, Pair::Bracket | Pair::EscapedBracket)
    }

    fn delimiter(self) -> Delimiter {
        match self {
            Pair::Paren => Delimiter::Paren,
            Pair::Bracket => Delimiter::Bracket,
            Pair::EscapedParen => Delimiter::EscapedParen,
            Pair::EscapedBracket => Delimiter::EscapedBracket,
        }
    }
}

struct Scanner<'a> {
    buf: &'a [u8],
    source: &'a [u8],
    tok: Vec<bool>,
    codes: Vec<Range<usize>>,
    steps: usize,
    dollar: Search,
    double: Search,
    newline: Search,
    paren: Search,
    bracket: Search,
    escaped_paren: Search,
    escaped_bracket: Search,
    environments: HashMap<String, Search>,
}

impl Scanner<'_> {
    fn run(&mut self) -> Vec<Found> {
        let len = self.buf.len();
        let mut out = Vec::new();
        let mut i = 0;
        while i < len {
            self.steps += 1;
            if !self.tok[i] {
                i += 1;
                continue;
            }
            let found = match self.buf[i] {
                b'\\' => self.escape(i),
                b'$' => self.dollar(i),
                _ => None,
            };
            match found {
                Some(found) => {
                    i = found.range.end;
                    out.push(found);
                }
                None => i += 1,
            }
        }
        out
    }

    fn escape(&mut self, i: usize) -> Option<Found> {
        let rest = &self.buf[i..];
        if rest.starts_with(b"\\\\(") {
            self.pair(i, 3, Pair::EscapedParen)
        } else if rest.starts_with(b"\\\\[") {
            self.pair(i, 3, Pair::EscapedBracket)
        } else if rest.starts_with(b"\\(") {
            self.pair(i, 2, Pair::Paren)
        } else if rest.starts_with(b"\\[") {
            self.pair(i, 2, Pair::Bracket)
        } else if rest.starts_with(b"\\begin{") {
            self.environment(i)
        } else {
            None
        }
    }

    /// A delimiter pair opened at `i` (`open` bytes long).
    fn pair(&mut self, i: usize, open: usize, kind: Pair) -> Option<Found> {
        let (buf, tok, len) = (self.buf, &self.tok, self.buf.len());
        let body = i + open;
        let close = kind.close();
        let search = match kind {
            Pair::Paren => &mut self.paren,
            Pair::Bracket => &mut self.bracket,
            Pair::EscapedParen => &mut self.escaped_paren,
            Pair::EscapedBracket => &mut self.escaped_bracket,
        };
        let f = search.find(body, len, |j| tok[j] && buf[j..].starts_with(close))?;
        if !kind.multi() {
            let nl = self
                .newline
                .find(body, len, |j| tok[j] && matches!(buf[j], b'\n' | b'\r'));
            if nl.is_some_and(|n| n < f) {
                return None;
            }
        }
        formula(
            self.source,
            i..f + close.len(),
            body..f,
            kind.multi(),
            kind.delimiter(),
        )
    }

    fn dollar(&mut self, i: usize) -> Option<Found> {
        let (buf, tok, len) = (self.buf, &self.tok, self.buf.len());
        if buf.get(i + 1) == Some(&b'$') {
            // `$$…$$` may span lines inside its block; an empty body is text.
            let body = i + 2;
            let f = self.double.find(body, len, |j| {
                tok[j] && buf[j] == b'$' && buf.get(j + 1) == Some(&b'$')
            })?;
            if f == body {
                return None;
            }
            return formula(
                self.source,
                i..f + 2,
                body..f,
                true,
                Delimiter::DoubleDollar,
            );
        }
        if let Ok(k) = self.codes.binary_search_by_key(&(i + 1), |c| c.start) {
            let code = self.codes[k].clone();
            if buf.get(code.end) == Some(&b'$') {
                let ticks = self.source[code.clone()]
                    .iter()
                    .take_while(|&&b| b == b'`')
                    .count();
                if code.end - code.start > 2 * ticks {
                    return formula(
                        self.source,
                        i..code.end + 1,
                        code.start + ticks..code.end - ticks,
                        false,
                        Delimiter::Backtick,
                    );
                }
            }
        }
        // `$…$`: the opener is followed by a non-space; the closer is preceded
        // by a non-space and not followed by a digit or a dollar. Never across
        // a line.
        if !buf.get(i + 1).is_some_and(|b| !b.is_ascii_whitespace()) {
            return None;
        }
        let body = i + 1;
        let f = self.dollar.find(body, len, |j| {
            tok[j]
                && buf[j] == b'$'
                && j > body
                && !buf[j - 1].is_ascii_whitespace()
                && !buf
                    .get(j + 1)
                    .is_some_and(|b| b.is_ascii_digit() || *b == b'$')
        })?;
        let nl = self
            .newline
            .find(body, len, |j| tok[j] && matches!(buf[j], b'\n' | b'\r'));
        if nl.is_some_and(|n| n < f) {
            return None;
        }
        formula(self.source, i..f + 1, body..f, false, Delimiter::Dollar)
    }

    /// `\begin{name}…\end{name}` for a named environment: the whole span is
    /// the body, delimiters and all.
    fn environment(&mut self, i: usize) -> Option<Found> {
        let buf = self.buf;
        let name_start = i + "\\begin{".len();
        let name_len = buf[name_start..]
            .iter()
            .take_while(|b| b.is_ascii_alphabetic() || **b == b'*')
            .count();
        let name = std::str::from_utf8(&buf[name_start..name_start + name_len]).ok()?;
        let base = name.trim_end_matches('*');
        if !ENVIRONMENTS.contains(&base) || buf.get(name_start + name_len) != Some(&b'}') {
            return None;
        }
        let end_pattern = format!("\\end{{{name}}}");
        let start = name_start + name_len + 1;
        let search = self.environments.entry(name.to_string()).or_default();
        let f = search.find(start, buf.len(), |j| {
            buf[j..].starts_with(end_pattern.as_bytes())
        })?;
        formula(
            self.source,
            i..f + end_pattern.len(),
            i..f + end_pattern.len(),
            true,
            Delimiter::Environment,
        )
    }
}

/// The length of a `typst` marker and the white space after it at the start of
/// `body`.
fn marker(body: &[u8]) -> Option<usize> {
    let rest = body.strip_prefix(b"typst")?;
    let spaces = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
    (spaces > 0).then_some(5 + spaces)
}

/// A formula's text without its `typst` marker, for a caller that has the text
/// alone (an editor's math node).
pub fn split_marker(text: &str) -> (Option<Language>, &str) {
    match marker(text.as_bytes()) {
        Some(skip) => (Some(Language::Typst), &text[skip..]),
        None => (None, text),
    }
}

/// Builds a formula when its body is within the bound, and reads a language
/// marker (`typst` and white space) at the start of the body.
fn formula(
    source: &[u8],
    range: Range<usize>,
    body: Range<usize>,
    display: bool,
    delimiter: Delimiter,
) -> Option<Found> {
    if body.len() > MAX_BODY {
        return None;
    }
    let mut body = body;
    let mut forced = None;
    if delimiter != Delimiter::Environment {
        if let Some(skip) = marker(&source[body.clone()]) {
            forced = Some(Language::Typst);
            body.start += skip;
        }
    }
    Some(Found {
        range,
        body,
        display,
        delimiter,
        forced,
    })
}
