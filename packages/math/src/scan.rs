//! The delimiter scan over one prose region. The region's bytes are the
//! source with code spans and other masked bytes set to zero, so no delimiter
//! can be found in them. Offsets are relative to the region; `source` is the
//! region's original text, used for bodies and language markers.

use crate::{Delimiter, Formula, Language, MAX_BODY};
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
        }
    }
}

/// The LaTeX environments the spec names as bare display math.
const ENVIRONMENTS: [&str; 14] = [
    "equation", "align", "gather", "multline", "eqnarray", "flalign", "alignat", "split", "cases",
    "array", "matrix", "pmatrix", "bmatrix", "vmatrix",
];

pub(crate) fn scan(buf: &[u8], source: &[u8], codes: &[Range<usize>]) -> Vec<Found> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        let found = match buf[i] {
            b'\\' => escape(buf, source, i),
            b'$' => dollar(buf, source, codes, i),
            _ => None,
        };
        match found {
            Some(found) => {
                i = found.range.end;
                out.push(found);
            }
            // An unmatched opener is text: skip all of it, so that `\\(` is not
            // read again as `\(`, and `$$` not as a `$` opener.
            None => i += unmatched_skip(buf, i),
        }
    }
    out
}

fn unmatched_skip(buf: &[u8], i: usize) -> usize {
    let rest = &buf[i..];
    if rest.starts_with(b"\\\\(") || rest.starts_with(b"\\\\[") {
        3
    } else if rest.starts_with(b"$$") || rest.starts_with(b"\\\\") || rest.starts_with(b"\\$") {
        2
    } else {
        1
    }
}

/// Escapes and the backslash delimiters: `\\(`, `\\[`, `\(`, `\[`, and
/// `\begin{…}`. An escaped backslash or dollar is text.
fn escape(buf: &[u8], source: &[u8], i: usize) -> Option<Found> {
    let rest = &buf[i..];
    if rest.starts_with(b"\\\\(") {
        pair(buf, source, i, 3, b"\\\\)", false, Delimiter::EscapedParen)
    } else if rest.starts_with(b"\\\\[") {
        pair(buf, source, i, 3, b"\\\\]", true, Delimiter::EscapedBracket)
    } else if rest.starts_with(b"\\(") {
        pair(buf, source, i, 2, b"\\)", false, Delimiter::Paren)
    } else if rest.starts_with(b"\\[") {
        pair(buf, source, i, 2, b"\\]", true, Delimiter::Bracket)
    } else if rest.starts_with(b"\\begin{") {
        environment(buf, source, i)
    } else {
        None
    }
}

/// A delimiter pair opened at `i` (`open` bytes long) that closes with `close`.
/// Display pairs may span lines inside their block; inline ones may not.
fn pair(
    buf: &[u8],
    source: &[u8],
    i: usize,
    open: usize,
    close: &[u8],
    multi: bool,
    delimiter: Delimiter,
) -> Option<Found> {
    let body = i + open;
    let mut j = body;
    while j < buf.len() {
        if buf[j..].starts_with(close) {
            return formula(source, i..j + close.len(), body..j, multi, delimiter);
        }
        if !multi && matches!(buf[j], b'\n' | b'\r') {
            return None;
        }
        j += if buf[j] == b'\\' { 2 } else { 1 };
    }
    None
}

/// `$`, `$$`, and the GitLab form `` $`…`$ ``.
fn dollar(buf: &[u8], source: &[u8], codes: &[Range<usize>], i: usize) -> Option<Found> {
    if buf.get(i + 1) == Some(&b'$') {
        // `$$…$$`: may span lines inside its block; an empty body is text.
        let body = i + 2;
        let mut j = body;
        while j + 1 < buf.len() {
            if buf[j] == b'\\' {
                j += 2;
                continue;
            }
            if buf[j] == b'$' && buf[j + 1] == b'$' {
                if j == body {
                    return None;
                }
                return formula(source, i..j + 2, body..j, true, Delimiter::DoubleDollar);
            }
            j += 1;
        }
        return None;
    }
    if let Some(code) = codes.iter().find(|c| c.start == i + 1) {
        if buf.get(code.end) == Some(&b'$') {
            let ticks = source[code.clone()]
                .iter()
                .take_while(|&&b| b == b'`')
                .count();
            if code.end - code.start > 2 * ticks {
                return formula(
                    source,
                    i..code.end + 1,
                    code.start + ticks..code.end - ticks,
                    false,
                    Delimiter::Backtick,
                );
            }
        }
    }
    // `$…$`: the opener is followed by a non-space; the closer is preceded by
    // a non-space and not followed by a digit. Never across a line.
    if !buf.get(i + 1).is_some_and(|b| !b.is_ascii_whitespace()) {
        return None;
    }
    let body = i + 1;
    let mut j = body;
    while j < buf.len() {
        match buf[j] {
            b'\\' => j += 2,
            b'\n' | b'\r' => return None,
            b'$' => {
                let closes = j > body
                    && !buf[j - 1].is_ascii_whitespace()
                    && !buf
                        .get(j + 1)
                        .is_some_and(|b| b.is_ascii_digit() || *b == b'$');
                if closes {
                    return formula(source, i..j + 1, body..j, false, Delimiter::Dollar);
                }
                j += 1;
            }
            _ => j += 1,
        }
    }
    None
}

/// `\begin{name}…\end{name}` for a named environment: the whole span is the body.
fn environment(buf: &[u8], source: &[u8], i: usize) -> Option<Found> {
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
    let close = format!("\\end{{{name}}}");
    let start = name_start + name_len + 1;
    let end = buf[start..]
        .windows(close.len())
        .position(|w| w == close.as_bytes())?
        + start
        + close.len();
    formula(source, i..end, i..end, true, Delimiter::Environment)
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
        if let Some(rest) = source[body.clone()].strip_prefix(b"typst") {
            if rest.first().is_some_and(|b| b.is_ascii_whitespace()) {
                forced = Some(Language::Typst);
                let spaces = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
                body.start += 5 + spaces;
            }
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
