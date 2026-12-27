//! The classifier on real formulas of both languages.

use crate::classify::signals;
use crate::names::{FUNCTIONS, WORDS};
use crate::*;

use Language::{Latex, Typst};

fn pick(text: &str) -> (Language, Reason) {
    let choice = classify(text, None, Preference::default());
    assert_eq!(choice.second, Some(choice.first.other()), "{text}");
    (choice.first, choice.reason)
}

#[test]
fn latex_formulas() {
    for text in [
        r"\int_0^1 x^2\,dx",
        r"\frac{a}{b} + \sqrt{2}",
        r"\frac{a}{",
        r"e^{i\pi} + 1 = 0",
        r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2}",
        r"\alpha \in \mathbb{R}",
        r"\sin x",
        r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
        r"\text{for all } x \in X",
        r"\operatorname{integral}(x)",
        r#"x = \text{"quoted"}"#,
        r"x_{max} - x_{min}",
        r"a_{ij}",
        r"e^{i pi}",
        r"f^{*} \circ g",
        r"\{ x : x > 0 \}",
        r"a\,b",
        r"\lim_{x \to 0} \frac{\sin x}{x}",
        r"{n \choose k}",
        r"{a, b}",
        r"a \\ b",
    ] {
        assert_eq!(pick(text), (Latex, Reason::LatexSignals), "{text}");
    }
}

#[test]
fn typst_formulas() {
    for text in [
        "integral_0^1 x^2 dif x",
        "alpha",
        "sin x",
        "sin(x)",
        "RR",
        "x in RR",
        "{x in RR | x > 0}",
        "frac(a, b)",
        "frac(a^2, 2)",
        "sqrt(2)",
        "root(3, x)",
        "sum_(i=1)^n i",
        "a_(i j)",
        "x^(n+1)",
        "arrow.r",
        "a arrow.r.long b",
        "lt.eq",
        "x -> oo",
        "f: A |-> B",
        "a => b",
        "a <=> b",
        "a != b",
        "e^(i pi) + 1 = 0",
        "2pi r",
        r#"x "if" x > 0"#,
        r#""a \" b""#,
        r#"mat(1, 2; 3, 4)"#,
        "vec(x, y)",
        "cases(1 \"if\" x > 0, 0 \"else\")",
        "lim_(x -> 0) (sin x)/x",
        "abs(x) <= norm(y)",
        "cal(A) subset.eq bb(R)",
        "hat(x) + tilde(y)",
        "x_max",
        r"a + b \ c = d quad",
        "EE[X] = mu",
    ] {
        assert_eq!(pick(text), (Typst, Reason::TypstSignals), "{text}");
    }
}

#[test]
fn formulas_valid_in_both_follow_the_order() {
    let typst_first = Preference {
        first: Typst,
        force: None,
    };
    for text in [
        "x^2 + y^2",
        "x^2+y^2",
        "a = b",
        "E = m c^2",
        "f(x) = 2x + 1",
        "x_1, ..., x_n",
        "AA^T = I",
        "n!=n(n-1)!",
        "a <= b >= c",
        "x^T A x",
        "",
        "α + β",
        r"a \ b",
    ] {
        assert_eq!(pick(text), (Latex, Reason::Tie), "{text}");
        let choice = classify(text, None, typst_first);
        assert_eq!(
            (choice.first, choice.second, choice.reason),
            (Typst, Some(Latex), Reason::Tie),
            "{text}"
        );
    }
}

/// No signal does not mean valid in both: the second renderer catches these.
#[test]
fn what_shows_nothing_follows_the_order_even_if_one_renderer_rejects_it() {
    for text in ["dx/dt", "5 kg", r#"a" + b"#] {
        assert_eq!(pick(text), (Latex, Reason::Tie), "{text}");
    }
}

#[test]
fn signals_beat_the_order() {
    let typst_first = Preference {
        first: Typst,
        force: None,
    };
    assert_eq!(classify(r"\alpha", None, typst_first).first, Latex);
    assert_eq!(classify("alpha", None, Preference::default()).first, Typst);
}

#[test]
fn force_and_the_marker_leave_one_renderer() {
    let forced = |force| Preference {
        first: Latex,
        force: Some(force),
    };
    let choice = classify(r"\alpha", None, forced(Typst));
    assert_eq!(
        (choice.first, choice.second, choice.reason),
        (Typst, None, Reason::Forced)
    );
    // The marker overrides force and detection.
    let choice = classify(r"\alpha", Some(Typst), forced(Latex));
    assert_eq!(
        (choice.first, choice.second, choice.reason),
        (Typst, None, Reason::Marker)
    );
    let choice = classify("integral dif x", Some(Latex), Preference::default());
    assert_eq!((choice.first, choice.second), (Latex, None));
}

#[test]
fn a_found_formula_is_classified_by_its_text_and_marker() {
    let source = "$x in RR$ $$typst a$$\n\n> $$\n> \\alpha\n> $$\n";
    let got: Vec<_> = find(source)
        .iter()
        .map(|f| {
            let c = f.classify(source, Preference::default());
            (c.first, c.reason)
        })
        .collect();
    assert_eq!(
        got,
        [
            (Typst, Reason::TypstSignals),
            (Typst, Reason::Marker),
            (Latex, Reason::LatexSignals),
        ]
    );
}

#[test]
fn evidence_names_the_signal_and_its_place() {
    let at = |text: &'static str| {
        let c = classify(text, None, Preference::default());
        (
            c.latex.map(|e| (e.signal, &text[e.at])),
            c.typst.map(|e| (e.signal, &text[e.at])),
        )
    };
    assert_eq!(
        at(r"{x} + \alpha"),
        (Some((LatexSignal::Command, r"\alpha")), None)
    );
    assert_eq!(
        at(r"\begin{align}"),
        (Some((LatexSignal::Environment, r"\begin")), None)
    );
    assert_eq!(at("a_{1}").0, Some((LatexSignal::ScriptBraces, "_{")));
    assert_eq!(at("a arrow.r b").1, Some((TypstSignal::Modifier, "arrow")));
    assert_eq!(at("y = frac(1, 2)").1, Some((TypstSignal::Call, "frac")));
    assert_eq!(at(r#"a "b c""#).1, Some((TypstSignal::Text, r#""b c""#)));
}

#[test]
fn the_name_lists_are_sorted_for_the_search() {
    for list in [WORDS, FUNCTIONS] {
        assert!(list.windows(2).all(|w| w[0] < w[1]));
    }
}

#[test]
fn hostile_input_is_read_once() {
    // Quadratic handling of quotes, escapes or words would not finish.
    for unit in [r#"\""#, "\"", "a", "\\", "_{", "{", "x.", "é\\é"] {
        let text = unit.repeat(1 << 20);
        signals(&text);
    }
    signals(&format!("\"{}", r#"\""#.repeat(1 << 20)));
}
