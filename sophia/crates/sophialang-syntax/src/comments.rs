//! Comments of a text, anchored to places in its definitions that survive
//! printing, and put back into a printed text (B-041). See `comments.md`.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use crate::ast::{SBody, SExpr, SItem, SKind};
use crate::diagnostic::{Diagnostic, Span};
use crate::lexer::{Limits, Tok, lex_with_comments};
use crate::parser::{parse, parse_file};

/// The longest path of an anchor. A comment deeper in a term moves to the
/// last anchor above it, which keeps anchors linear in the text.
const MAX_PATH: usize = 256;

/// Which part of a definition an anchor is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// The definition as a whole: a comment above it.
    Definition,
    /// The body of a function, constant or test.
    Body,
    Constructor(u32),
    Field(u32),
    Premise(u32),
}

/// A place a comment sits above, in no profile's spelling: a part of the
/// definition and the child indices ([`sophialang_core::Term::children`])
/// from its term to a node.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Anchor {
    pub part: Part,
    pub path: Vec<u32>,
    /// Above the `match` case whose body the node is, not above the node.
    pub case: bool,
}

impl Anchor {
    pub fn definition() -> Self {
        Anchor::new(Part::Definition, Vec::new())
    }

    fn new(part: Part, path: Vec<u32>) -> Self {
        Anchor {
            part,
            path,
            case: false,
        }
    }
}

impl fmt::Display for Anchor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.part {
            Part::Definition => f.write_str("def")?,
            Part::Body => f.write_str("body")?,
            Part::Constructor(i) => write!(f, "con{i}")?,
            Part::Field(i) => write!(f, "field{i}")?,
            Part::Premise(i) => write!(f, "premise{i}")?,
        }
        for i in &self.path {
            write!(f, "/{i}")?;
        }
        if self.case {
            f.write_str("^")?;
        }
        Ok(())
    }
}

impl FromStr for Anchor {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let (s, case) = match s.strip_suffix('^') {
            Some(s) => (s, true),
            None => (s, false),
        };
        let mut segments = s.split('/');
        let head = segments.next().ok_or(())?;
        let index = |rest: &str| rest.parse::<u32>().map_err(|_| ());
        let part = if head == "def" {
            Part::Definition
        } else if head == "body" {
            Part::Body
        } else if let Some(i) = head.strip_prefix("con") {
            Part::Constructor(index(i)?)
        } else if let Some(i) = head.strip_prefix("field") {
            Part::Field(index(i)?)
        } else if let Some(i) = head.strip_prefix("premise") {
            Part::Premise(index(i)?)
        } else {
            return Err(());
        };
        let path = segments.map(index).collect::<Result<_, _>>()?;
        Ok(Anchor { part, path, case })
    }
}

/// The comment lines above one anchor, each without its `#` or `//`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub anchor: Anchor,
    pub lines: Vec<String>,
}

/// The comments of one definition of a text, in the text's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemComments {
    pub item: String,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    /// One entry per definition that has comments.
    pub items: Vec<ItemComments>,
    /// Lines that are the namespace's and no definition's: above `namespace`
    /// in a file, above [`HEAD_END`] in an editor's text.
    pub head: Vec<String>,
    /// Lines after the last definition: no definition's.
    pub trailing: Vec<String>,
}

/// The line Sophia writes into a text under the namespace's own comments, so
/// that they are not read back as the first definition's.
pub const HEAD_END: &str = "#! The comments above are the namespace's, not a definition's.";

/// Every place of `item` a comment can sit above, with the span of what is
/// there; outer places before inner ones.
pub fn anchors(item: &SItem) -> Vec<(Anchor, Span)> {
    let mut out = vec![(Anchor::definition(), item.span)];
    let body = match &item.body {
        // A method's text is a function's.
        SBody::Method { body, .. } => body,
        b => b,
    };
    match body {
        SBody::Sugar { params, body, .. } => {
            // The core body is one lambda per parameter around `body`.
            term_anchors(body, vec![0; params.len()], &mut out);
        }
        SBody::Typed { body, .. } | SBody::Test { body } => {
            term_anchors(body, Vec::new(), &mut out);
        }
        SBody::Constant { value, .. } => term_anchors(value, Vec::new(), &mut out),
        SBody::Data { constructors, .. } => {
            for (i, (_, ty)) in constructors.iter().enumerate() {
                out.push((
                    Anchor::new(Part::Constructor(i as u32), Vec::new()),
                    ty.span,
                ));
            }
        }
        SBody::Layout { fields, .. } | SBody::Struct { fields, .. } => {
            for (i, (_, ty)) in fields.iter().enumerate() {
                out.push((Anchor::new(Part::Field(i as u32), Vec::new()), ty.span));
            }
        }
        SBody::Rule { premises, .. } => {
            for (i, p) in premises.iter().enumerate() {
                out.push((Anchor::new(Part::Premise(i as u32), Vec::new()), p.span));
            }
        }
        SBody::Relation { .. }
        | SBody::Postulate { .. }
        | SBody::Abstract { .. }
        | SBody::Generic => {}
        SBody::Method { .. } => {}
    }
    out
}

/// The statements and `match` cases of a body: the body, every `let`, what
/// follows a chain of them, and every case. The child indices are those of
/// the term the elaborator builds.
fn term_anchors(body: &SExpr, mut path: Vec<u32>, out: &mut Vec<(Anchor, Span)>) {
    enum Step<'e> {
        /// Go to child `index` of the node at depth `depth`; `statement` if
        /// it is one whatever its kind.
        Visit(&'e SExpr, usize, Option<u32>, bool),
        Case(usize, u32, Span),
    }
    let base = path.len();
    if base > MAX_PATH {
        return;
    }
    let mut stack = vec![Step::Visit(body, base, None, true)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Case(depth, index, span) => {
                path.truncate(depth);
                path.push(index);
                out.push((
                    Anchor {
                        part: Part::Body,
                        path: path.clone(),
                        case: true,
                    },
                    span,
                ));
            }
            Step::Visit(e, depth, index, statement) => {
                path.truncate(depth);
                path.extend(index);
                if path.len() > MAX_PATH {
                    continue;
                }
                if statement || matches!(e.kind, SKind::Let(..)) {
                    out.push((Anchor::new(Part::Body, path.clone()), e.span));
                }
                let depth = path.len();
                let mut kids: Vec<Step> = Vec::new();
                let mut child = |x, i: usize, statement| {
                    kids.push(Step::Visit(x, depth, Some(i as u32), statement));
                };
                match &e.kind {
                    SKind::Let(b, value, rest) => {
                        let at = usize::from(b.ty.is_some());
                        child(value, at, false);
                        child(rest, at + 1, true);
                    }
                    SKind::Match {
                        scrutinee,
                        data,
                        motive,
                        cases,
                    } => {
                        child(scrutinee, 0, false);
                        let first = 1 + usize::from(data.is_some()) + usize::from(motive.is_some());
                        for (i, c) in cases.iter().enumerate() {
                            let at = (first + i) as u32;
                            kids.push(Step::Case(depth, at, c.span));
                            kids.push(Step::Visit(&c.body, depth, Some(at), false));
                        }
                    }
                    SKind::Lam(b, rest) => child(rest, usize::from(b.ty.is_some()), false),
                    SKind::Pi(_, rest) => child(rest, 1, false),
                    SKind::Call(head, args) => {
                        child(head, 0, false);
                        for (i, a) in args.iter().enumerate() {
                            child(a, i + 1, false);
                        }
                    }
                    SKind::BinOp(_, l, r) => {
                        child(l, 1, false);
                        child(r, 2, false);
                    }
                    SKind::Hole(x) | SKind::Unsafe(_, x) | SKind::ConIndex(x, _) => {
                        child(x, 0, false);
                    }
                    _ => {}
                }
                stack.extend(kids.into_iter().rev());
            }
        }
    }
}

/// Byte offsets of line starts.
struct Lines(Vec<usize>);

impl Lines {
    fn new(text: &str) -> Lines {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Lines(starts)
    }

    fn of(&self, offset: usize) -> usize {
        self.0.partition_point(|&s| s <= offset) - 1
    }
}

/// The comments of `text`, each anchored. A comment on a line of its own
/// belongs to what starts on the next line of code, one after code to what
/// starts on its line; otherwise to the innermost place around it. Lines
/// that start with `#!` are Sophia's remarks and are not taken.
pub fn extract(text: &str, limits: Limits) -> Result<Extracted, Diagnostic> {
    let items = parse(text, limits)?;
    let (_, comments) = lex_with_comments(text)?;
    let first = items.first().map_or(text.len(), |i| i.span.start);
    let head_end = comments
        .iter()
        .take_while(|c| c.start < first)
        .find(|c| text[c.start..c.end].trim_end() == HEAD_END)
        .map_or(0, |c| c.end);
    anchored(text, &items, head_end)
}

/// [`extract`] for a source file (SPEC-012). What is above its `namespace`
/// line, or on it, is the head.
pub fn extract_file(text: &str, limits: Limits) -> Result<Extracted, Diagnostic> {
    let (_, items) = parse_file(text, limits)?;
    let (tokens, _) = lex_with_comments(text)?;
    let namespace_line = tokens
        .iter()
        .find(|t| !matches!(t.tok, Tok::Newline))
        .map_or(0, |t| {
            text[t.span.end..]
                .find('\n')
                .map_or(text.len(), |i| t.span.end + i)
        });
    anchored(text, &items, namespace_line)
}

/// The comments of `text`, of `items` parsed from it, from `after` on.
fn anchored(text: &str, items: &[SItem], after: usize) -> Result<Extracted, Diagnostic> {
    let (tokens, comments) = lex_with_comments(text)?;
    let code: Vec<usize> = tokens
        .iter()
        .filter(|t| !matches!(t.tok, Tok::Newline | Tok::Eof))
        .map(|t| t.span.start)
        .collect();
    let lines = Lines::new(text);
    let mut out = Extracted::default();
    let mut current: Option<(usize, Places)> = None;
    // Where each anchor of the current item is in its list of comments.
    let mut seen: HashMap<Anchor, usize> = HashMap::new();
    for c in comments {
        let raw = &text[c.start..c.end];
        let marker = if raw.starts_with("//") { 2 } else { 1 };
        let line = raw[marker..].trim_end();
        if raw.starts_with("#!") {
            continue;
        }
        if c.start < after {
            out.head.push(line.to_string());
            continue;
        }
        let own_line = text[lines.0[lines.of(c.start)]..c.start].trim().is_empty();
        let item = if own_line {
            let k = items.partition_point(|i| i.span.end <= c.start);
            (k < items.len()).then_some(k)
        } else {
            items
                .partition_point(|i| i.span.start <= c.start)
                .checked_sub(1)
        };
        let Some(k) = item else {
            out.trailing.push(line.to_string());
            continue;
        };
        if current.as_ref().is_none_or(|x| x.0 != k) {
            current = Some((k, Places::new(&items[k], &lines)));
            seen.clear();
        }
        let places = &mut current.as_mut().expect("set above").1;
        let target = if own_line {
            let next = code.partition_point(|&s| s < c.end);
            code.get(next).map(|&s| lines.of(s))
        } else {
            Some(lines.of(c.start))
        };
        let anchor = target
            .and_then(|l| places.starting_on(l))
            .unwrap_or_else(|| places.around(c));
        let name = &items[k].name;
        if out.items.last().is_none_or(|i| i.item != *name) {
            out.items.push(ItemComments {
                item: name.clone(),
                comments: Vec::new(),
            });
        }
        let found = &mut out.items.last_mut().expect("pushed above").comments;
        let at = *seen.entry(anchor.clone()).or_insert_with(|| {
            found.push(Comment {
                anchor,
                lines: Vec::new(),
            });
            found.len() - 1
        });
        found[at].lines.push(line.to_string());
    }
    Ok(out)
}

/// The places of one item, for comments asked about in text order.
struct Places {
    /// By start, outer before inner.
    all: Vec<(Anchor, Span)>,
    /// (line, the first place that starts on it).
    first: Vec<(usize, usize)>,
    /// The places around the last comment, outermost first.
    open: Vec<usize>,
    next: usize,
}

impl Places {
    fn new(item: &SItem, lines: &Lines) -> Places {
        let mut all = anchors(item);
        all.sort_by_key(|(_, s)| (s.start, Reverse(s.end)));
        let mut first: Vec<(usize, usize)> = all
            .iter()
            .enumerate()
            .map(|(i, (_, s))| (lines.of(s.start), i))
            .collect();
        first.dedup_by_key(|x| x.0);
        Places {
            all,
            first,
            open: Vec::new(),
            next: 0,
        }
    }

    fn starting_on(&self, line: usize) -> Option<Anchor> {
        let i = self.first.binary_search_by_key(&line, |x| x.0).ok()?;
        Some(self.all[self.first[i].1].0.clone())
    }

    /// The innermost place around `comment`, which no earlier one passed.
    fn around(&mut self, comment: Span) -> Anchor {
        while let Some((_, span)) = self.all.get(self.next)
            && span.start <= comment.start
        {
            // Spans nest: what ended before this one starts is closed.
            while self
                .open
                .last()
                .is_some_and(|&i| self.all[i].1.end <= span.start)
            {
                self.open.pop();
            }
            self.open.push(self.next);
            self.next += 1;
        }
        while self
            .open
            .last()
            .is_some_and(|&i| self.all[i].1.end < comment.end)
        {
            self.open.pop();
        }
        self.open
            .last()
            .map_or_else(Anchor::definition, |&i| self.all[i].0.clone())
    }
}

/// The `#!` lines of `text` that `written`, the text Sophia itself wrote,
/// does not have: someone else wrote them, and they are not kept. A warning
/// each.
pub fn unkept(text: &str, written: &str) -> Vec<Diagnostic> {
    let remarks = |text: &str| -> Vec<(Span, String)> {
        let comments = lex_with_comments(text).map(|x| x.1).unwrap_or_default();
        comments
            .into_iter()
            .map(|c| (c, text[c.start..c.end].trim_end().to_string()))
            .filter(|(_, line)| line.starts_with("#!"))
            .collect()
    };
    let mut known: HashMap<String, usize> = HashMap::new();
    for (_, line) in remarks(written) {
        *known.entry(line).or_default() += 1;
    }
    remarks(text)
        .into_iter()
        .filter(|(_, line)| match known.get_mut(line) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .map(|(span, _)| {
            Diagnostic::warning(
                span,
                "this line is not kept: `#!` is reserved for Sophia's remarks; \
                 start a comment with `#`",
            )
        })
        .collect()
}

/// One comment line of `line`, which is data: nothing in it can end the
/// comment, make the lexer read an id, or pass for a remark of Sophia's.
fn comment_line(out: &mut String, indent: &str, line: &str) {
    for part in line.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        let part: String = part
            .chars()
            .filter(|c| *c == '\t' || !c.is_control())
            .collect();
        out.push_str(indent);
        out.push('#');
        if part.starts_with(|c: char| c.is_ascii_hexdigit() || c == '#' || c == '!') {
            out.push(' ');
        }
        out.push_str(&part);
        out.push('\n');
    }
}

/// Comment `lines` as text, a line each.
pub fn block(lines: &[String]) -> String {
    let mut out = String::new();
    for l in lines {
        comment_line(&mut out, "", l);
    }
    out
}

/// `text`, a printed text, with `comments` above their places. A place the
/// text does not have gives way to the nearest one above it; the comments of
/// a definition the text does not have are not placed. A text that cannot be
/// read gets them all above it.
pub fn insert(text: &str, comments: &[ItemComments]) -> String {
    let unlimited = Limits {
        max_bytes: usize::MAX,
        max_nodes: usize::MAX,
        max_definitions: usize::MAX,
    };
    let read = parse(text, unlimited);
    let unreadable = read.is_err();
    let items = read.unwrap_or_default();
    let lines = Lines::new(text);
    // (line, comment lines), stably sorted by line.
    let mut above: Vec<(usize, &[String])> = Vec::new();
    for set in comments {
        let item = items.iter().find(|i| i.name == set.item);
        if item.is_none() && !unreadable {
            continue;
        }
        let places: HashMap<Anchor, Span> = item.map(anchors).into_iter().flatten().collect();
        for c in &set.comments {
            let mut want = c.anchor.clone();
            let line = loop {
                if let Some(s) = places.get(&want) {
                    break lines.of(s.start);
                }
                if want.case {
                    want.case = false;
                } else if want.path.pop().is_none() {
                    break item.map_or(0, |i| lines.of(i.span.start));
                }
            };
            above.push((line, &c.lines));
        }
    }
    above.sort_by_key(|x| x.0);
    let mut out = String::with_capacity(text.len());
    let mut next = above.into_iter().peekable();
    for (n, line) in text.split_inclusive('\n').enumerate() {
        while let Some((_, comment)) = next.next_if(|x| x.0 == n) {
            let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            for l in comment {
                comment_line(&mut out, indent, l);
            }
        }
        out.push_str(line);
    }
    out
}
