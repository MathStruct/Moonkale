//! Hybrid search over the indexed text: BM25 over chunks, optionally fused
//! with cosine similarity of chunk embeddings (reciprocal-rank fusion).
//! Everything is in memory and rebuilt with the index; embeddings are
//! filled in by [`crate::IndexSource`] when an embedder is configured.
//!
//! In Markdown, formulas are indexed as math (WP-36, `math_tokens`): their
//! delimiters are not words, and their own words are marked as math.

use moonkale_core::{ContentRef, Node, NodeId};
use std::collections::HashMap;

/// ~40 lines per chunk, split on blank lines when possible.
const CHUNK_LINES: usize = 40;
const MIN_CHUNK_LINES: usize = 8;

/// First character of a math token. [`tokenize`] never gives one.
const MATH: char = '$';
/// The longest formula indexed as a whole, in bytes without white space.
const MAX_FORMULA: usize = 256;
/// How much more a whole formula counts than one of its words.
const FORMULA_WEIGHT: f32 = 3.0;

#[derive(Clone, Debug)]
pub struct Chunk {
    pub file: NodeId,
    pub path: String,
    /// 0-based inclusive line range.
    pub start_line: u32,
    pub end_line: u32,
    pub text: String,
    tokens: Vec<String>,
    /// The math tokens again, each with its line within the chunk.
    math: Vec<(u32, String)>,
    pub embedding: Option<Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub file: NodeId,
    pub path: String,
    pub line: u32,
    pub score: f32,
    pub snippet: String,
}

#[derive(Default)]
pub struct SearchIndex {
    chunks: Vec<Chunk>,
    /// Document frequency per token.
    df: HashMap<String, u32>,
    total_tokens: usize,
}

impl SearchIndex {
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn embedded_count(&self) -> usize {
        self.chunks.iter().filter(|c| c.embedding.is_some()).count()
    }

    /// Replace `file`'s chunks with a fresh split of `text`.
    pub fn set_file(&mut self, file: &Node, text: &str) {
        self.remove_file(file.id);
        let markdown = match &file.content {
            Some(ContentRef::Text { lang: Some(l), .. }) => l == "markdown",
            _ => file.language_hint() == Some("markdown"),
        };
        let (masked, math) = if markdown {
            math_tokens(text)
        } else {
            (None, Vec::new())
        };
        let prose = masked.as_deref().unwrap_or(text);
        for (start, end, body) in split(text) {
            let offset = body.as_ptr() as usize - text.as_ptr() as usize;
            let mut tokens = tokenize(&prose[offset..offset + body.len()]);
            let from = math.partition_point(|(line, _)| (*line as usize) < start);
            let math: Vec<(u32, String)> = math[from..]
                .iter()
                .take_while(|(line, _)| *line as usize <= end)
                .map(|(line, token)| (line - start as u32, token.clone()))
                .collect();
            tokens.extend(math.iter().map(|(_, token)| token.clone()));
            for t in tokens.iter().collect::<std::collections::HashSet<_>>() {
                *self.df.entry(t.clone()).or_default() += 1;
            }
            self.total_tokens += tokens.len();
            self.chunks.push(Chunk {
                file: file.id,
                path: file.native_key.clone(),
                start_line: start as u32,
                end_line: end as u32,
                text: body.to_string(),
                tokens,
                math,
                embedding: None,
            });
        }
    }

    pub fn remove_file(&mut self, file: NodeId) {
        let (gone, keep): (Vec<Chunk>, Vec<Chunk>) = std::mem::take(&mut self.chunks)
            .into_iter()
            .partition(|c| c.file == file);
        self.chunks = keep;
        for c in gone {
            self.total_tokens -= c.tokens.len();
            for t in c.tokens.iter().collect::<std::collections::HashSet<_>>() {
                if let Some(n) = self.df.get_mut(t) {
                    *n = n.saturating_sub(1);
                }
            }
        }
    }

    /// Chunks without an embedding yet: `(index, text)`.
    pub fn pending_embeddings(&self, max: usize) -> Vec<(usize, String)> {
        self.chunks
            .iter()
            .enumerate()
            .filter(|(_, c)| c.embedding.is_none())
            .take(max)
            .map(|(i, c)| (i, format!("{}\n{}", c.path, c.text)))
            .collect()
    }

    pub fn set_embedding(&mut self, index: usize, vector: Vec<f32>) {
        if let Some(c) = self.chunks.get_mut(index) {
            c.embedding = Some(vector);
        }
    }

    /// BM25 ranking; `query_vector` adds a cosine ranking fused by RRF.
    pub fn search(&self, query: &str, query_vector: Option<&[f32]>, limit: usize) -> Vec<Hit> {
        let q = terms(query);
        if q.is_empty() && query_vector.is_none() {
            return Vec::new();
        }
        let n = self.chunks.len().max(1) as f32;
        let avg = self.total_tokens as f32 / n;
        let (k1, b) = (1.2f32, 0.75f32);
        let mut bm25: Vec<(usize, f32)> = self
            .chunks
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                let len = c.tokens.len() as f32;
                let mut score = 0.0;
                for term in &q {
                    let tf = c.tokens.iter().filter(|t| term.matches(t)).count() as f32;
                    if tf == 0.0 {
                        continue;
                    }
                    let df: u32 = term.forms.iter().filter_map(|t| self.df.get(t)).sum();
                    let df = (df as f32).min(n);
                    let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                    score += term.weight * idf * (tf * (k1 + 1.0))
                        / (tf + k1 * (1.0 - b + b * len / avg.max(1.0)));
                }
                (score > 0.0).then_some((i, score))
            })
            .collect();
        bm25.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let mut fused: HashMap<usize, f32> = HashMap::new();
        let k = 60.0f32;
        for (rank, (i, _)) in bm25.iter().enumerate() {
            *fused.entry(*i).or_default() += 1.0 / (k + rank as f32 + 1.0);
        }
        if let Some(qv) = query_vector {
            let mut cos: Vec<(usize, f32)> = self
                .chunks
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.embedding.as_ref().map(|e| (i, cosine(qv, e))))
                .filter(|(_, s)| *s > 0.0)
                .collect();
            cos.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            for (rank, (i, _)) in cos.iter().take(limit * 4).enumerate() {
                *fused.entry(*i).or_default() += 1.0 / (k + rank as f32 + 1.0);
            }
        }
        let mut ranked: Vec<(usize, f32)> = fused.into_iter().collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        ranked
            .into_iter()
            .take(limit)
            .map(|(i, score)| {
                let c = &self.chunks[i];
                let (line, snippet) = best_line(c, &q);
                Hit {
                    file: c.file,
                    path: c.path.clone(),
                    line,
                    score,
                    snippet,
                }
            })
            .collect()
    }
}

/// The chunk line that matches most query terms (else the first), 1-based.
fn best_line(c: &Chunk, q: &[Term]) -> (u32, String) {
    let mut best = (0usize, 0.0f32);
    let mut math = c.math.as_slice();
    for (i, line) in c.text.lines().enumerate() {
        let mut toks = tokenize(line);
        let here = math.partition_point(|(at, _)| *at as usize <= i);
        toks.extend(math[..here].iter().map(|(_, token)| token.clone()));
        math = &math[here..];
        let hits: f32 = q
            .iter()
            .filter(|term| toks.iter().any(|t| term.matches(t)))
            .map(|term| term.weight)
            .sum();
        if hits > best.1 {
            best = (i, hits);
        }
    }
    let line = c.text.lines().nth(best.0).unwrap_or("").trim();
    let snippet: String = line.chars().take(160).collect();
    (c.start_line + best.0 as u32 + 1, snippet)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

/// One thing a query asks for, in any of its forms.
struct Term {
    forms: Vec<String>,
    weight: f32,
}

impl Term {
    fn matches(&self, token: &str) -> bool {
        self.forms.iter().any(|form| form == token)
    }
}

/// A word of the query also finds the same word in a formula. A formula
/// in the query (`$x^2$`) finds formulas only, the same one first.
fn terms(query: &str) -> Vec<Term> {
    let (masked, math) = math_tokens(query);
    let mut out: Vec<Term> = tokenize(masked.as_deref().unwrap_or(query))
        .into_iter()
        .map(|word| Term {
            forms: vec![format!("{MATH}{word}"), word],
            weight: 1.0,
        })
        .collect();
    out.extend(math.into_iter().map(|(_, token)| Term {
        weight: if token.starts_with("$=") {
            FORMULA_WEIGHT
        } else {
            1.0
        },
        forms: vec![token],
    }));
    out
}

/// The formulas of a Markdown text: the text with them blanked out (`None`
/// when there are none), and their tokens with 0-based line numbers, in
/// order. A token is a word of a formula (`$alpha`, also single letters and
/// digits, lower case) or a whole formula without white space
/// (`$=x^2+y^2`, case kept). Linear in the text.
fn math_tokens(text: &str) -> (Option<String>, Vec<(u32, String)>) {
    let formulas = moonkale_math::find(text);
    if formulas.is_empty() {
        return (None, Vec::new());
    }
    let mut masked = String::with_capacity(text.len());
    let mut tokens = Vec::new();
    let (mut at, mut line) = (0, 0u32);
    let newlines = |s: &str| s.matches('\n').count() as u32;
    for formula in &formulas {
        masked.push_str(&text[at..formula.range.start]);
        for c in text[formula.range.clone()].chars() {
            // As many bytes as it had, so that offsets hold.
            match c {
                '\n' | '\r' => masked.push(c),
                _ => (0..c.len_utf8()).for_each(|_| masked.push(' ')),
            }
        }
        line += newlines(&text[at..formula.body.start]);
        let body = &text[formula.body.clone()];
        // The whole formula stands at its first line that says something.
        let blank = body.len() - body.trim_start().len();
        let whole: String = formula
            .text(text)
            .chars()
            .filter(|c| !c.is_whitespace())
            .take(MAX_FORMULA + 1)
            .collect();
        if !whole.is_empty() && whole.len() <= MAX_FORMULA {
            tokens.push((line + newlines(&body[..blank]), format!("{MATH}={whole}")));
        }
        for (n, part) in body.split('\n').enumerate() {
            tokens.extend(
                part.split(|c: char| !c.is_alphanumeric())
                    .filter(|w| !w.is_empty())
                    .map(|w| (line + n as u32, format!("{MATH}{}", w.to_lowercase()))),
            );
        }
        line += newlines(&text[formula.body.start..formula.range.end]);
        at = formula.range.end;
    }
    masked.push_str(&text[at..]);
    // Whole formulas were put at a later line than words before them.
    tokens.sort_by_key(|(line, _)| *line);
    (Some(masked), tokens)
}

/// Lowercased alphanumeric words, 2+ chars; `snake_case` and `camelCase`
/// split into parts as well as kept whole.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if word.len() < 2 {
            continue;
        }
        let lower = word.to_lowercase();
        out.push(lower.trim_matches('_').to_string());
        let parts: Vec<String> = split_ident(word);
        if parts.len() > 1 {
            out.extend(parts);
        }
    }
    out.retain(|t| t.len() >= 2);
    out
}

fn split_ident(word: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = word.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if c.is_uppercase() && i > 0 && chars[i - 1].is_lowercase() && !cur.is_empty() {
            parts.push(std::mem::take(&mut cur));
        }
        cur.push(c.to_ascii_lowercase());
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

/// `(start_line, end_line, text)` chunks of roughly [`CHUNK_LINES`] lines,
/// cut at blank lines when one is near the boundary.
fn split(text: &str) -> Vec<(usize, usize, &str)> {
    let lines: Vec<(usize, &str)> = text.lines().enumerate().collect();
    let offsets: Vec<usize> = {
        let mut v = Vec::with_capacity(lines.len() + 1);
        let mut o = 0;
        for l in text.lines() {
            v.push(o);
            // `lines()` strips a trailing `\r` too, but a CRLF terminator is
            // 2 bytes — advance by the real terminator width so offsets stay
            // on char boundaries (and on the true line starts) for slicing.
            o += l.len();
            if text[o..].starts_with("\r\n") {
                o += 2;
            } else {
                o += 1;
            }
        }
        v.push(text.len());
        v
    };
    let mut out = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let mut end = (start + CHUNK_LINES).min(lines.len());
        if end < lines.len() {
            // Prefer a blank line in the last third of the window.
            if let Some(cut) = (start + MIN_CHUNK_LINES..end)
                .rev()
                .find(|&i| lines[i].1.trim().is_empty())
            {
                end = cut;
            }
        }
        if end <= start {
            end = start + 1;
        }
        let body = &text[offsets[start]..offsets[end].min(text.len())];
        if !body.trim().is_empty() {
            out.push((start, end - 1, body));
        }
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use moonkale_core::{NodeKind, SourceId, Version};

    fn node(path: &str) -> Node {
        let sid = SourceId::new("folder:/x");
        Node {
            props: Default::default(),
            id: NodeId::derive(&sid, path),
            source: sid,
            kind: NodeKind::File,
            label: path.into(),
            native_key: path.into(),
            content: None,
            version: Version::default(),
        }
    }

    #[test]
    fn bm25_ranks_the_matching_file_first_with_a_line_number() {
        let mut s = SearchIndex::default();
        s.set_file(
            &node("a.md"),
            "# Alpha\n\nThis page talks about graph layouts.\n",
        );
        s.set_file(
            &node("b.rs"),
            "fn parse_stack_trace(s: &str) {}\n\nfn main() {}\n",
        );
        let hits = s.search("stack trace", None, 5);
        assert_eq!(hits[0].path, "b.rs");
        assert_eq!(hits[0].line, 1);
        assert!(hits[0].snippet.contains("parse_stack_trace"));
        assert_eq!(s.search("layouts", None, 5)[0].path, "a.md");
        assert!(s.search("zzz", None, 5).is_empty());
    }

    #[test]
    fn formulas_are_indexed_as_math() {
        let mut s = SearchIndex::default();
        let notes = "# Notes\n\nThe area.\n\n\\[\n\\int_0^1 x^2 \\, dx\n\\]\n";
        s.set_file(&node("a.md"), notes);
        s.set_file(&node("b.md"), "Prose about x and \\(y^2\\), begin here.\n");
        s.set_file(&node("c.rs"), "// $\\int_0^1 x^2 \\, dx$\n");
        // The formula, written with any delimiters and spacing.
        let hits = s.search("$\\int_0^1 x^2\\,dx$", None, 5);
        assert_eq!(hits[0].path, "a.md");
        assert_eq!(hits[0].line, 6);
        assert!(hits[0].snippet.starts_with("\\int_0^1"));
        // A formula is not looked for in code.
        assert!(hits.iter().all(|h| h.path != "c.rs"), "{hits:?}");
        // Short formulas have no prose word at all.
        assert_eq!(s.search("\\(y^2\\)", None, 5)[0].path, "b.md");
        // A word finds it in a formula too.
        assert!(s.search("int", None, 5).iter().any(|h| h.path == "a.md"));
        // Delimiters are not words.
        s.set_file(&node("d.md"), "```math typst\nalpha\n```\n");
        assert!(s.search("typst", None, 5).is_empty());
        assert_eq!(s.search("alpha", None, 5)[0].path, "d.md");
        // Removing a file takes its math with it.
        for path in ["a.md", "b.md", "c.rs", "d.md"] {
            s.remove_file(node(path).id);
        }
        assert!(s.df.values().all(|n| *n == 0));
    }

    #[test]
    fn many_formulas_are_indexed_quickly() {
        let text = "a \\(x_1 + y\\) b $z^2$ c\n\n\\[\n\\frac{1}{2}\n\\]\n\n".repeat(8000);
        assert!(text.len() > 300_000);
        let started = std::time::Instant::now();
        let mut s = SearchIndex::default();
        s.set_file(&node("big.md"), &text);
        assert_eq!(s.search("$z^2$", None, 5).len(), 5);
        // Generous: a debug build on a loaded runner.
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }

    #[test]
    fn refresh_replaces_chunks_and_vectors_fuse() {
        let mut s = SearchIndex::default();
        s.set_file(&node("a.md"), "old words here\n");
        s.set_file(&node("a.md"), "new words here\n");
        assert_eq!(s.chunk_count(), 1);
        assert!(s.search("old", None, 5).is_empty());
        let pending = s.pending_embeddings(10);
        assert_eq!(pending.len(), 1);
        s.set_embedding(0, vec![1.0, 0.0]);
        assert_eq!(s.embedded_count(), 1);
        let hits = s.search("nothing-in-bm25", Some(&[1.0, 0.0]), 5);
        assert_eq!(hits.len(), 1, "vector-only hit");
    }

    #[test]
    fn splits_long_text_at_blank_lines() {
        let mut text = String::new();
        for i in 0..100 {
            text.push_str(&format!("line {i}\n"));
            if i % 30 == 29 {
                text.push('\n');
            }
        }
        let parts = split(&text);
        assert!(parts.len() >= 3);
        assert_eq!(parts[0].0, 0);
        assert!(parts.windows(2).all(|w| w[1].0 == w[0].1 + 1));
    }
    #[test]
    fn crlf_files_chunk_on_char_boundaries() {
        // 1 byte of offset drift per CRLF line previously put a later chunk
        // seam inside the multi-byte `é` and panicked the slice in `split`.
        let text = "café\r\n".repeat(120) + "xyz\r\n";
        let parts = split(&text);
        assert!(!parts.is_empty());
        // Chunk bodies stay valid slices of the original text.
        let joined: usize = parts.iter().map(|p| p.2.len()).sum();
        assert!(joined <= text.len());
        assert!(parts.iter().all(|p| text.contains(p.2)));
        // Same content must chunk identically with LF endings.
        let lf_text = text.replace("\r\n", "\n");
        let lf = split(&lf_text);
        assert_eq!(parts.len(), lf.len());
        assert_eq!(parts[0].2.replace("\r\n", "\n"), lf[0].2);
    }

    #[test]
    fn set_file_survives_crlf_with_multibyte_text() {
        let mut s = SearchIndex::default();
        s.set_file(&node("notes.md"), &("café\r\n".repeat(120) + "xyz\r\n"));
        let hits = s.search("café", None, 5);
        assert_eq!(hits[0].path, "notes.md");
        assert_eq!(s.search("xyz", None, 5)[0].path, "notes.md");
    }
}
