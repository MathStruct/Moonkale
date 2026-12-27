//! The table tests: every delimiter of the spec, the exclusions (prices, code,
//! HTML, link destinations, front matter, tables), the markers, the container
//! prefixes, and the work bound.

use super::*;

/// (delimiter, display, body text) of every formula of `source`.
fn found(source: &str) -> Vec<(Delimiter, bool, &str)> {
    find(source)
        .into_iter()
        .map(|f| (f.delimiter, f.display, &source[f.body]))
        .collect()
}

/// (delimiter, display, text without container prefixes) of every formula.
fn texts(source: &str) -> Vec<(Delimiter, bool, String)> {
    find(source)
        .into_iter()
        .map(|f| (f.delimiter, f.display, f.text(source).into_owned()))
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
    assert!(find("$20,000 and USD$30").is_empty());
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
fn link_destinations_and_reference_definitions_are_not_prose() {
    assert!(find("[a](http://host/$x$)").is_empty());
    assert_eq!(found("[$x$](u)"), [(Delimiter::Dollar, false, "x")]);
    assert!(find("<http://host/$x$>").is_empty());
    assert!(find("[x]: http://h/$a$\n").is_empty());
}

#[test]
fn tables_hold_their_cells_math() {
    // Two columns in the delimiter row, three cells in the header: no table,
    // so the line is a paragraph and `$b|c$` is a formula with a pipe in it.
    assert_eq!(
        found("| $a$ | $b|c$ |\n|--|--|\n"),
        [
            (Delimiter::Dollar, false, "a"),
            (Delimiter::Dollar, false, "b|c")
        ]
    );
    // Three columns: the pipe splits the cell (as in GFM), so only `a` is math.
    assert_eq!(
        found("| $a$ | $b|c$ |\n|--|--|--|\n"),
        [(Delimiter::Dollar, false, "a")]
    );
    // An escaped pipe keeps the cell. The body holds `\|` as written; a later
    // slice that renders it must unescape it.
    assert_eq!(
        found("| $a$ | $b\\|c$ |\n|--|--|--|\n"),
        [
            (Delimiter::Dollar, false, "a"),
            (Delimiter::Dollar, false, "b\\|c")
        ]
    );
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
fn a_double_dollar_is_display_only_when_it_stands_alone() {
    // Other text on the same line makes it inline.
    assert_eq!(found("a $$x$$ b"), [(Delimiter::DoubleDollar, false, "x")]);
    // Alone on its line, it is display, quoted or not.
    assert_eq!(found("$$x$$"), [(Delimiter::DoubleDollar, true, "x")]);
    assert_eq!(found("> $$x$$"), [(Delimiter::DoubleDollar, true, "x")]);
    // A list item, a numbered item, a task item and a quoted item start the
    // block's content too.
    for start in ["- ", "1. ", "- [ ] ", "- > "] {
        let source = format!("{start}$$x$$");
        assert_eq!(
            found(&source),
            [(Delimiter::DoubleDollar, true, "x")],
            "{source:?}"
        );
    }
    // A formula on a line of its own is display (see the table test below).
    assert_eq!(found("a\n$$x$$"), [(Delimiter::DoubleDollar, true, "x")]);
}

#[test]
fn a_fence_with_tildes_is_a_math_fence() {
    assert_eq!(
        found("~~~math\nx\n~~~\n"),
        [(Delimiter::Fence, true, "x\n")]
    );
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
    // The KaTeX environments of the list, and only those.
    for name in ["gathered", "aligned", "Bmatrix", "Vmatrix", "smallmatrix"] {
        let source = format!("\\begin{{{name}}}\na\n\\end{{{name}}}");
        assert_eq!(find(&source).len(), 1, "{name}");
    }
    // dcases and CD are KaTeX environments too.
    assert_eq!(find("\\begin{dcases}\na\n\\end{dcases}").len(), 1);
    assert_eq!(find("\\begin{CD}\na\n\\end{CD}").len(), 1);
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

#[test]
fn a_quoted_display_formula_drops_the_quote_markers() {
    assert_eq!(
        texts("> $$\n> a\n> b\n> $$"),
        [(Delimiter::DoubleDollar, true, "\na\nb\n".to_string())]
    );
}

#[test]
fn a_nested_quote_drops_every_marker() {
    assert_eq!(
        texts("> > $$\n> > a\n> > $$"),
        [(Delimiter::DoubleDollar, true, "\na\n".to_string())]
    );
}

#[test]
fn a_list_item_drops_its_indentation() {
    assert_eq!(
        texts("- $$\n  a\n  $$"),
        [(Delimiter::DoubleDollar, true, "\na\n".to_string())]
    );
}

#[test]
fn a_quoted_fence_drops_the_quote_markers() {
    assert_eq!(
        texts("> ```math\n> a\n> b\n> ```"),
        [(Delimiter::Fence, true, "a\nb\n".to_string())]
    );
    assert_eq!(
        texts("- ```math\n  a\n  b\n  ```"),
        [(Delimiter::Fence, true, "a\nb\n".to_string())]
    );
}

#[test]
fn a_formula_without_prefixes_is_borrowed() {
    let source = "$a$";
    let f = find(source);
    assert!(matches!(f[0].text(source), Cow::Borrowed("a")));
}

/// The work of a unit repeated: every unit is an opener or a closer that
/// the old scan rescanned. The work must grow with the input, not with its
/// square. Work is counted in loop steps, so the test does not depend on time.
#[test]
fn work_grows_linearly_for_every_unit_that_used_to_be_quadratic() {
    let units = [
        "\\[a ",
        "\\\\[a ",
        "\\(a ",
        "$a ",
        "\\begin{equation}a ",
        "`a` $b ",
        "$`a` ",
        "`a`\n\n",
        "$$a",
        "a $$\\$",
        "$$a$$ ",
    ];
    for unit in units {
        let small = find_counted(&unit.repeat(2_000)).1;
        let large = find_counted(&unit.repeat(8_000)).1;
        // Four times the input gives about four times the work; quadratic
        // work would give sixteen.
        assert!(
            large <= 6 * small,
            "{unit:?}: {small} steps at 2000 units, {large} at 8000"
        );
    }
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
            f.text(seed);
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

/// Where a `$$…$$` is display: when its line's content starts with it and only
/// white space follows it on its last line, across the containers and text
/// around it. One table, so each case is checked the same way.
#[test]
fn a_double_dollar_is_display_when_it_starts_its_line() {
    let cases: [(&str, &[bool]); 16] = [
        ("text:\n$$\nx\n$$\nmore", &[true]),
        ("a\n$$x$$\nb", &[true]),
        ("> a\n> $$x$$", &[true]),
        ("- a\n  $$x$$", &[true]),
        ("$$x$$\n$$y$$", &[true, true]),
        ("- $$x$$", &[true]),
        ("- [ ] $$x$$", &[true]),
        ("# $$x$$", &[true]),
        ("text $$x$$", &[false]),
        ("$$x$$ text", &[false]),
        ("*a* $$x$$", &[false]),
        ("`c` $$x$$", &[false]),
        ("<b>q</b> $$x$$", &[false]),
        ("`a\nb` $$x$$", &[false]),
        ("a $$x$$ b\n$$y$$", &[false, true]),
        ("$$x$$ $$y$$", &[false, false]),
    ];
    for (source, expected) in cases {
        let got: Vec<bool> = find(source)
            .iter()
            .filter(|f| f.delimiter == Delimiter::DoubleDollar)
            .map(|f| f.display)
            .collect();
        assert_eq!(got, expected, "{source:?}");
    }
}

/// Text after a nested block, or in a metadata block in the middle of a file,
/// once reopened its region at an earlier block and found formulas twice, or
/// inside code.
#[test]
fn a_region_never_reaches_back_over_an_earlier_block() {
    for (source, want) in [
        ("$a$\n--\n---\n$\n---\n`$s", vec!["$a$"]),
        ("$a$\n\n---\n$m$\n---\n", vec!["$a$"]),
        ("- > $a$\n\n  $b$", vec!["$a$", "$b$"]),
        ("- > $a$\n  - x\n  $b$", vec!["$a$", "$b$"]),
        ("- # $a$\n  $b$", vec!["$a$", "$b$"]),
        ("- ```\n  $x$\n  ```\n  $b$", vec!["$b$"]),
        ("- <div>\n  $x$\n  </div>\n\n  $b$", vec!["$b$"]),
        ("- a\n  ***\n  \\(b\\)", vec!["\\(b\\)"]),
        ("- # h\n  \\(b\\)", vec!["\\(b\\)"]),
    ] {
        let got: Vec<&str> = find(source).into_iter().map(|f| &source[f.range]).collect();
        assert_eq!(got, want, "{source:?}");
    }
}
