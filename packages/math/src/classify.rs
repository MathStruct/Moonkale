//! Which renderer a formula should try first (WP-36, section 2 of the
//! specification). Math of one language often parses in the other (KaTeX draws
//! `integral_0^1 x^2 dif x` as italic letters), so the order comes from the
//! signals in the text, not from who parses it. Nothing is rendered here.
//!
//! The order of precedence:
//! 1. the formula's own marker (`$$typst …$$`): only that renderer;
//! 2. the `force` setting: only that renderer;
//! 3. a strong LaTeX signal (a `\command`, `_{…}`, `^{…}`): LaTeX;
//! 4. any Typst signal: Typst;
//! 5. a weak LaTeX signal (other braces, `\,` and the like): LaTeX;
//! 6. none, a tie: the first renderer of the order.
//!
//! In 3 to 6 the other renderer is the second to try.

use crate::names::{FUNCTIONS, WORDS};
use crate::{Formula, Language};
use std::ops::Range;

impl Language {
    pub fn other(self) -> Language {
        match self {
            Language::Latex => Language::Typst,
            Language::Typst => Language::Latex,
        }
    }
}

/// The math settings the classifier reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preference {
    /// The first renderer of `order`: the tie-break.
    pub first: Language,
    /// `force`: detection is off.
    pub force: Option<Language>,
}

impl Default for Preference {
    fn default() -> Self {
        Preference {
            first: Language::Latex,
            force: None,
        }
    }
}

/// What shows that a formula is LaTeX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LatexSignal {
    /// `\frac`, `\alpha`, …
    Command,
    /// `\begin{…}`.
    Environment,
    /// `_{…}` or `^{…}`.
    ScriptBraces,
    /// Other braces. Weak: Typst draws them as they are.
    Braces,
    /// `\,`, `\{`, `\\` and the like. Weak: Typst has escapes too.
    Escape,
}

impl LatexSignal {
    fn strong(self) -> bool {
        matches!(
            self,
            LatexSignal::Command | LatexSignal::Environment | LatexSignal::ScriptBraces
        )
    }
}

/// What shows that a formula is Typst.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypstSignal {
    /// A symbol or operator name without a backslash: `alpha`, `RR`, `dif`.
    Word,
    /// A name with a modifier: `arrow.r`.
    Modifier,
    /// `frac(a, b)` and the other math functions.
    Call,
    /// Quoted text, `"…"`.
    Text,
    /// `_(…)` or `^(…)`.
    ScriptParens,
    /// `->`, `=>`, `!=` and the like.
    Shorthand,
}

/// One signal and where it stands in the classified text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence<S> {
    pub signal: S,
    pub at: Range<usize>,
}

/// Why the renderers are tried in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Marker,
    Forced,
    LatexSignals,
    TypstSignals,
    /// Neither language shows: the order of the settings.
    Tie,
}

/// The classifier's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub first: Language,
    /// What to try when `first` fails; none under a marker or `force`.
    pub second: Option<Language>,
    pub reason: Reason,
    /// The first strong LaTeX signal, else the first weak one.
    pub latex: Option<Evidence<LatexSignal>>,
    /// The first Typst signal.
    pub typst: Option<Evidence<TypstSignal>>,
}

impl Formula {
    /// `classify` for this formula of `source`. Evidence offsets refer to
    /// `self.text(source)`.
    pub fn classify(&self, source: &str, preference: Preference) -> Choice {
        classify(&self.text(source), self.forced, preference)
    }
}

/// The renderers to try for the formula `text` (without delimiters), in order.
/// `marker` is the language the formula says it is. Work is linear in `text`.
pub fn classify(text: &str, marker: Option<Language>, preference: Preference) -> Choice {
    let (latex, typst) = signals(text);
    let (first, reason) = if let Some(marker) = marker {
        (marker, Reason::Marker)
    } else if let Some(force) = preference.force {
        (force, Reason::Forced)
    } else if latex.as_ref().is_some_and(|e| e.signal.strong()) {
        (Language::Latex, Reason::LatexSignals)
    } else if typst.is_some() {
        (Language::Typst, Reason::TypstSignals)
    } else if latex.is_some() {
        (Language::Latex, Reason::LatexSignals)
    } else {
        (preference.first, Reason::Tie)
    };
    let fixed = matches!(reason, Reason::Marker | Reason::Forced);
    Choice {
        first,
        second: (!fixed).then(|| first.other()),
        reason,
        latex,
        typst,
    }
}

type Signals = (Option<Evidence<LatexSignal>>, Option<Evidence<TypstSignal>>);

/// One pass over the text.
pub(crate) fn signals(text: &str) -> Signals {
    let bytes = text.as_bytes();
    let mut latex: Option<Evidence<LatexSignal>> = None;
    let mut typst: Option<Evidence<TypstSignal>> = None;
    let mut see_latex = |signal: LatexSignal, at: Range<usize>| {
        let better = latex
            .as_ref()
            .is_none_or(|e| !e.signal.strong() && signal.strong());
        if better {
            latex = Some(Evidence { signal, at });
        }
    };
    let mut see_typst = |signal: TypstSignal, at: Range<usize>| {
        typst.get_or_insert(Evidence { signal, at });
    };
    // Cleared once a quote has no partner: no later one is searched again.
    let mut quotes = true;
    let mut i = 0;
    while i < bytes.len() {
        let next = bytes.get(i + 1).copied();
        match bytes[i] {
            b'\\' => match next {
                Some(c) if c.is_ascii_alphabetic() => {
                    let end = word_end(bytes, i + 1);
                    let signal = if &bytes[i + 1..end] == b"begin" && bytes.get(end) == Some(&b'{')
                    {
                        LatexSignal::Environment
                    } else {
                        LatexSignal::Command
                    };
                    see_latex(signal, i..end);
                    i = end;
                }
                Some(b',' | b';' | b':' | b'!' | b'{' | b'}' | b'|' | b'\\') => {
                    see_latex(LatexSignal::Escape, i..i + 2);
                    i += 2;
                }
                // Another escaped byte, or a line break: neither says anything.
                Some(c) if c.is_ascii() => i += 2,
                _ => i += 1,
            },
            b'{' => {
                see_latex(LatexSignal::Braces, i..i + 1);
                i += 1;
            }
            b'_' | b'^' if next == Some(b'{') => {
                see_latex(LatexSignal::ScriptBraces, i..i + 2);
                i += 2;
            }
            b'_' | b'^' if next == Some(b'(') => {
                see_typst(TypstSignal::ScriptParens, i..i + 2);
                i += 2;
            }
            b'"' if quotes => match string_end(bytes, i) {
                Some(end) => {
                    see_typst(TypstSignal::Text, i..end);
                    i = end;
                }
                None => {
                    quotes = false;
                    i += 1;
                }
            },
            b'-' | b'=' if next == Some(b'>') => {
                see_typst(TypstSignal::Shorthand, i..i + 2);
                i += 2;
            }
            // `n!=n(n-1)!` is a factorial: only a free-standing `!=` counts.
            b'!' if next == Some(b'=') && i > 0 && bytes[i - 1] == b' ' => {
                see_typst(TypstSignal::Shorthand, i..i + 2);
                i += 2;
            }
            c if c.is_ascii_alphabetic() => {
                let end = word_end(bytes, i);
                if let Some(signal) = name(bytes, i, end) {
                    see_typst(signal, i..end);
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    (latex, typst)
}

fn word_end(bytes: &[u8], from: usize) -> usize {
    bytes[from..]
        .iter()
        .position(|b| !b.is_ascii_alphabetic())
        .map_or(bytes.len(), |n| from + n)
}

/// The end of the string that opens at `at`, past its closing quote.
fn string_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// The signal of the word `bytes[from..to]`, if Typst knows it.
fn name(bytes: &[u8], from: usize, to: usize) -> Option<TypstSignal> {
    let word = std::str::from_utf8(&bytes[from..to]).ok()?;
    let after = bytes.get(to).copied();
    if after == Some(b'(') && FUNCTIONS.binary_search(&word).is_ok() {
        return Some(TypstSignal::Call);
    }
    if WORDS.binary_search(&word).is_err() {
        return None;
    }
    // `AA^T` is a matrix times its transpose, not a double-struck A.
    let double = word.len() == 2 && word.as_bytes()[0] == word.as_bytes()[1];
    if double && word.as_bytes()[0].is_ascii_uppercase() && bytes[to..].starts_with(b"^T") {
        return None;
    }
    let modified =
        after == Some(b'.') && bytes.get(to + 1).is_some_and(|b| b.is_ascii_alphabetic());
    Some(if modified {
        TypstSignal::Modifier
    } else {
        TypstSignal::Word
    })
}
