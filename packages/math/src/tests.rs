//! The table tests of slice 1: every delimiter of the spec, the exclusions
//! (prices, code, HTML, link destinations, front matter), and the markers.

use super::*;

/// (delimiter, display, body text) of every formula of `source`.
fn found(source: &str) -> Vec<(Delimiter, bool, &str)> {
    find(source)
        .into_iter()
        .map(|f| (f.delimiter, f.display, &source[f.body]))
        .collect()
}

#[test]
fn every_delimiter_of_the_table_is_read() {
    assert_eq!(found("a $x^2$ b"), [(Delimiter::Dollar, false, "x^2")]);
    assert_eq!(found("$$x^2$$"), [(Delimiter::DoubleDollar, true, "x^2")]);
    assert_eq!(found(r"\(x\)"), [(Delimiter::Paren, false, "x")]);
    assert_eq!(found(r"\[x\]"), [(Delimiter::Bracket, true, "x")]);
    assert_eq!(found(r"\\(x\\)"), [(Delimiter::EscapedParen, false, "x")]);
    assert_eq!(found(r"\\[x\\]"), [(Delimiter::EscapedBracket, true, "x")]);
    assert_eq!(found("$`x`$"), [(Delimiter::Backtick, false, "x")]);
    assert_eq!(
        found("```math\nx\n```\n"),
        [(Delimiter::Fence, true, "x\n")]
    );
    let env = "\\begin{equation}\na=b\n\\end{equation}";
    assert_eq!(found(env), [(Delimiter::Environment, true, env)]);
}

#[test]
fn a_price_is_text_and_a_closer_before_a_digit_does_not_close() {
    assert!(find("costs $5 and $10").is_empty());
    assert!(find("costs $5 and $6").is_empty());
    assert!(find("$x$5").is_empty());
    assert!(find(r"\$5 and \$6").is_empty());
}

#[test]
fn code_spans_fences_and_html_keep_their_source() {
    assert!(find("`$x$`").is_empty());
    assert!(find("``a $x$ b``").is_empty());
    assert!(find("```\n$x$\n```").is_empty());
    assert!(find("<div>\n$x$\n</div>\n").is_empty());
    assert!(find("---\ntitle: $x$\n---\n").is_empty());
}

#[test]
fn link_destinations_are_not_prose_but_link_text_is() {
    assert!(find("[a](http://host/$x$)").is_empty());
    assert_eq!(found("[$x$](u)"), [(Delimiter::Dollar, false, "x")]);
    assert!(find("<http://host/$x$>").is_empty());
}

#[test]
fn unclosed_delimiters_are_text() {
    for source in ["$x", "$$x", r"\(x", r"\[x", r"\\(x", "$`x"] {
        assert!(find(source).is_empty(), "{source}");
    }
}

#[test]
fn inline_forms_do_not_span_lines_and_display_forms_may() {
    assert!(find("$a\nb$").is_empty());
    assert!(find("\\(a\nb\\)").is_empty());
    assert_eq!(
        found("$$\na\n$$"),
        [(Delimiter::DoubleDollar, true, "\na\n")]
    );
    assert_eq!(found("\\[\na\n\\]"), [(Delimiter::Bracket, true, "\na\n")]);
}

#[test]
fn a_language_marker_is_typst_only_as_a_word_of_its_own() {
    let source = "$$typst integral_0^1 x dif x$$";
    let typst = find(source);
    assert_eq!(typst[0].forced, Some(Language::Typst));
    assert_eq!(&source[typst[0].body.clone()], "integral_0^1 x dif x");
    let word = find("$$typstx$$");
    assert_eq!(word[0].forced, None);
    let fence = find("```math typst\nx\n```\n");
    assert_eq!(fence[0].forced, Some(Language::Typst));
}

#[test]
fn the_bare_environments_of_the_spec_are_display_math() {
    let source = "\\begin{align*}\na &= b \\\\\n\\end{align*}";
    let f = find(source);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].range, 0..source.len());
    assert_eq!(f[0].delimiter, Delimiter::Environment);
    assert!(find("\\begin{itemize}\n\\end{itemize}").is_empty());
}

#[test]
fn oversized_bodies_and_control_characters_keep_source() {
    assert!(find(&format!("$${}$$", "x".repeat(MAX_BODY + 1))).is_empty());
    assert!(find("$x\u{0}$").is_empty());
}

#[test]
fn formulas_come_in_order_and_do_not_overlap() {
    let source = "$a$ and \\(b\\)\n\n$$c$$ then `$d$`";
    let all = find(source);
    let mut end = 0;
    for f in &all {
        assert!(f.range.start >= end, "{all:?}");
        assert!(source.get(f.range.clone()).is_some());
        end = f.range.end;
    }
    assert_eq!(all.len(), 3);
}

/// Every fuzz seed of the math corpus holds the invariants of the shared
/// parser (the fuzz target checks the same on any input).
#[test]
fn corpus_seeds_hold_the_invariants() {
    for seed in [
        include_str!("../../../fuzz/corpus/math_delimiters/basic.md"),
        include_str!("../../../fuzz/corpus/math_delimiters/exclusions.md"),
        include_str!("../../../fuzz/corpus/math_delimiters/forms.md"),
        include_str!("../../../fuzz/corpus/math_delimiters/prices-and-code.md"),
        include_str!("../../../fuzz/corpus/math_delimiters/p-212-overlap.md"),
    ] {
        let mut end = 0;
        for f in find(seed) {
            assert!(f.range.start >= end, "{f:?}");
            assert!(f.body.start >= f.range.start && f.body.end <= f.range.end);
            end = f.range.end;
        }
    }
    // The seeds with the forms and the prices give what the spec says.
    let forms = find(include_str!(
        "../../../fuzz/corpus/math_delimiters/forms.md"
    ));
    assert!(forms
        .iter()
        .any(|f| f.delimiter == Delimiter::Fence && f.forced.is_none()));
    assert!(forms
        .iter()
        .any(|f| f.delimiter == Delimiter::Fence && f.forced == Some(Language::Typst)));
    assert!(forms.iter().any(|f| f.delimiter == Delimiter::Environment));
    let prices = include_str!("../../../fuzz/corpus/math_delimiters/prices-and-code.md");
    assert!(find(prices).is_empty(), "prices and code are text");
}
