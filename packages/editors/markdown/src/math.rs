//! Which renderer a formula of the rich editor ends up with (WP-36). The view
//! draws KaTeX itself and says why when it cannot; this decides, with
//! `moonkale_math::classify`, whether to use that, to compile the formula with
//! Typst, or to show the source as an error. Typst formulas of one batch go to
//! the platform's compiler in one request.

use moonkale_ext_api::MathSource;
use moonkale_math::{classify, find, split_marker, unwrap_code, Choice, Language, Preference};
use serde::Serialize;

/// The most formulas and source in one compile request (the server's caps).
const BATCH: usize = 64;
const BATCH_BYTES: usize = 256 * 1024;
/// The most source of one formula.
const FORMULA_BYTES: usize = 16 * 1024;

/// A formula the view asks about.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: u32,
    /// The node's text, with its `typst` marker if it has one.
    pub tex: String,
    pub display: bool,
    /// What a wrapped formula said it is (`$$typst`, ```` ```math latex ````).
    pub marker: Option<Language>,
    /// Why KaTeX cannot draw it; `None` when it can.
    pub katex_error: Option<String>,
}

/// What the view shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "use", rename_all = "camelCase")]
pub enum Answer {
    Katex,
    Svg {
        svg: String,
    },
    /// Every renderer that was tried failed: the source, outlined, with their
    /// messages.
    Error {
        latex: Option<String>,
        typst: Option<String>,
    },
    /// No Typst compiler to reach: the source with a note.
    Note {
        latex: Option<String>,
    },
    /// What a wrapped formula holds: the view asks again with it.
    Formula {
        tex: String,
        display: bool,
        marker: Option<&'static str>,
    },
    /// The code holds no formula (any more): it stays as it is.
    Source,
}

/// A marker's name in the protocol.
pub fn language(name: Option<&str>) -> Option<Language> {
    match name {
        Some("typst") => Some(Language::Typst),
        Some("latex") => Some(Language::Latex),
        _ => None,
    }
}

/// Read the formula in the code of a wrapped one, with the shared parser.
pub fn unwrap(code: &str) -> Answer {
    let source = unwrap_code(code);
    match find(&source).first() {
        Some(formula) => Answer::Formula {
            tex: formula.text(&source).trim().to_string(),
            display: formula.display,
            marker: formula.forced.map(|l| match l {
                Language::Typst => "typst",
                Language::Latex => "latex",
            }),
        },
        None => Answer::Source,
    }
}

/// A request with its classification.
pub struct Planned {
    request: Request,
    choice: Choice,
    typst: Option<MathSource>,
}

fn may_use(choice: &Choice, language: Language) -> bool {
    choice.first == language || choice.second == Some(language)
}

pub fn plan(request: Request, preference: Preference) -> Planned {
    let (written, tex) = split_marker(&request.tex);
    let marker = request.marker.or(written);
    let choice = classify(tex, marker, preference);
    let katex_draws_it = choice.first == Language::Latex && request.katex_error.is_none();
    let typst = (!katex_draws_it
        && may_use(&choice, Language::Typst)
        && tex.len() <= FORMULA_BYTES)
        .then(|| MathSource {
            tex: tex.to_string(),
            display: request.display,
        });
    Planned {
        request,
        choice,
        typst,
    }
}

/// Take the first batch off `queue`, within the caps of one request.
pub fn take_batch(queue: &mut Vec<Request>, preference: Preference) -> Vec<Planned> {
    let mut bytes = 0;
    let mut n = 0;
    while n < queue.len().min(BATCH) {
        bytes += queue[n].tex.len().min(FORMULA_BYTES);
        if n > 0 && bytes > BATCH_BYTES {
            break;
        }
        n += 1;
    }
    queue.drain(..n).map(|r| plan(r, preference)).collect()
}

/// The formulas of a batch that need Typst, in order.
pub fn typst_sources(batch: &[Planned]) -> Vec<MathSource> {
    batch.iter().filter_map(|p| p.typst.clone()).collect()
}

/// The answers, `compiled` being the result for [`typst_sources`] (`None`: no
/// compiler was reached).
pub fn answers(
    batch: Vec<Planned>,
    compiled: Option<Vec<Result<String, String>>>,
) -> Vec<(u32, Answer)> {
    let reached = compiled.is_some();
    let mut compiled = compiled.unwrap_or_default().into_iter();
    batch
        .into_iter()
        .map(|planned| {
            let id = planned.request.id;
            let katex_ok = planned.request.katex_error.is_none();
            let latex_allowed = may_use(&planned.choice, Language::Latex);
            let latex = latex_allowed
                .then(|| planned.request.katex_error.clone())
                .flatten();
            let result = planned
                .typst
                .as_ref()
                .and_then(|_| compiled.next())
                .map(|r| {
                    r.and_then(|svg| {
                        if crate::typst_preview::plain_svg(&svg) {
                            Ok(svg)
                        } else {
                            Err("the SVG holds a script or embedded HTML".to_string())
                        }
                    })
                });
            let answer = match result {
                Some(Ok(svg)) => Answer::Svg { svg },
                // KaTeX draws it: first choice, or what is left.
                _ if latex_allowed && katex_ok => Answer::Katex,
                Some(Err(typst)) => Answer::Error {
                    latex,
                    typst: Some(typst),
                },
                None if planned.typst.is_some() && !reached => Answer::Note { latex },
                None => Answer::Error { latex, typst: None },
            };
            (id, answer)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(tex: &str, katex_error: Option<&str>) -> Request {
        Request {
            id: 1,
            tex: tex.to_string(),
            display: false,
            marker: None,
            katex_error: katex_error.map(str::to_string),
        }
    }

    /// The Typst source asked for, and the answer to `compiled`.
    fn run(
        tex: &str,
        katex_error: Option<&str>,
        compiled: Option<Result<&str, &str>>,
    ) -> (Option<String>, Answer) {
        let batch = vec![plan(request(tex, katex_error), Preference::default())];
        let asked = typst_sources(&batch).pop().map(|s| s.tex);
        let compiled = compiled.map(|c| {
            asked
                .iter()
                .map(|_| c.map(str::to_string).map_err(str::to_string))
                .collect()
        });
        let answer = answers(batch, compiled).pop().unwrap().1;
        (asked, answer)
    }

    const SVG: &str = "<svg></svg>";

    fn svg() -> Answer {
        Answer::Svg { svg: SVG.into() }
    }

    fn error(latex: Option<&str>, typst: Option<&str>) -> Answer {
        Answer::Error {
            latex: latex.map(str::to_string),
            typst: typst.map(str::to_string),
        }
    }

    #[test]
    fn latex_that_katex_draws_needs_no_compiler() {
        assert_eq!(run(r"\alpha", None, None), (None, Answer::Katex));
        assert_eq!(run("x^2 + y^2", None, None), (None, Answer::Katex));
    }

    #[test]
    fn typst_that_katex_accepts_goes_to_typst() {
        let (asked, answer) = run("integral_0^1 x dif x", None, Some(Ok(SVG)));
        assert_eq!(asked.as_deref(), Some("integral_0^1 x dif x"));
        assert_eq!(answer, svg());
    }

    #[test]
    fn the_other_renderer_is_the_fallback() {
        // LaTeX first, KaTeX fails, Typst draws it.
        assert_eq!(run("x/", Some("k"), Some(Ok(SVG))).1, svg());
        // Typst first, Typst fails, KaTeX draws it.
        assert_eq!(run("sin x", None, Some(Err("t"))).1, Answer::Katex);
        // Both fail: both messages.
        assert_eq!(
            run(r"\frac{a}{", Some("k"), Some(Err("t"))).1,
            error(Some("k"), Some("t"))
        );
    }

    #[test]
    fn the_marker_leaves_typst_only() {
        let (asked, answer) = run("typst x + y", None, Some(Err("t")));
        assert_eq!(asked.as_deref(), Some("x + y"));
        assert_eq!(answer, error(None, Some("t")));
    }

    #[test]
    fn without_a_compiler_katex_draws_what_it_can_else_a_note() {
        assert_eq!(run("sin x", None, None).1, Answer::Katex);
        assert_eq!(
            run("frac(a, b) #x", Some("k"), None).1,
            Answer::Note {
                latex: Some("k".into())
            }
        );
        assert_eq!(run("typst a", None, None).1, Answer::Note { latex: None });
    }

    #[test]
    fn an_svg_with_a_script_is_an_error() {
        let (_, answer) = run("alpha", Some("k"), Some(Ok("<svg><script></script></svg>")));
        assert!(matches!(answer, Answer::Error { typst: Some(_), .. }));
    }

    #[test]
    fn the_preference_decides_ties_and_force() {
        let typst = Preference {
            first: Language::Typst,
            force: None,
        };
        let forced = Preference {
            first: Language::Latex,
            force: Some(Language::Latex),
        };
        let asked = |tex, preference| typst_sources(&[plan(request(tex, None), preference)]).pop();
        assert!(asked("x^2 + y^2", typst).is_some());
        assert!(asked("integral x", forced).is_none());
    }

    #[test]
    fn a_wrapped_formula_is_read_by_the_shared_parser() {
        let formula = |tex: &str, display, marker| Answer::Formula {
            tex: tex.into(),
            display,
            marker,
        };
        assert_eq!(unwrap("\u{2063}\\(a\\,b\\)"), formula("a\\,b", false, None));
        assert_eq!(
            unwrap("\u{2063}\\[\u{2424}x\u{2424}\\]"),
            formula("x", true, None)
        );
        assert_eq!(
            unwrap("\u{2063}$$typst a$$"),
            formula("a", true, Some("typst"))
        );
        assert_eq!(
            unwrap("\u{2063}```math latex\nb\n```"),
            formula("b", true, Some("latex"))
        );
        assert_eq!(unwrap("\u{2063}edited away"), Answer::Source);
    }

    #[test]
    fn a_batch_keeps_to_the_caps_of_a_request() {
        let mut queue = vec![request("alpha", None); BATCH + 3];
        assert_eq!(take_batch(&mut queue, Preference::default()).len(), BATCH);
        assert_eq!(queue.len(), 3);
        let big = "a".repeat(FORMULA_BYTES);
        let mut queue = vec![request(&big, None); BATCH];
        assert_eq!(
            take_batch(&mut queue, Preference::default()).len(),
            BATCH_BYTES / FORMULA_BYTES
        );
    }
}
