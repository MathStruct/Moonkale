//! Exercise production source directly, without compiling the Dioxus UI.
//! Source paths deliberately keep fuzzing tied to the parser that ships.
#[allow(dead_code)]
#[path = "../../packages/ext-api/src/flow.rs"]
pub mod flow;
#[path = "../../packages/code-view/src/markdown_guard.rs"]
mod markdown_guard;
#[allow(dead_code)]
#[path = "../../packages/code-view/src/native_math_parser.rs"]
mod math;

/// The shared parser of WP-36 (`moonkale-math`): every formula of every form is
/// ordered, disjoint, on char boundaries, its body inside its span and within
/// the bound. The body is the source span; `text` (the formula without the
/// container prefixes) is never longer than the body and stays within the bound.
pub fn math_find(source: &str) {
    let mut end = 0;
    for formula in moonkale_math::find(source) {
        assert!(formula.range.start >= end, "overlap: {formula:?}");
        assert!(formula.range.start <= formula.range.end);
        assert!(source.get(formula.range.clone()).is_some());
        assert!(source.get(formula.body.clone()).is_some());
        assert!(formula.range.start <= formula.body.start);
        assert!(formula.body.start <= formula.body.end);
        assert!(formula.body.end <= formula.range.end);
        assert!(formula.body.len() <= moonkale_math::MAX_BODY);
        let text = formula.text(source);
        assert!(text.len() <= formula.body.len(), "{formula:?}");
        assert!(text.len() <= moonkale_math::MAX_BODY);
        math_classify(&text, formula.forced);
        end = formula.range.end;
    }
}

/// The classifier (`moonkale_math::classify`) on any text: the marker and
/// `force` leave one renderer, everything else names both, and the evidence
/// lies on char boundaries of the text.
pub fn math_classify(text: &str, marker: Option<moonkale_math::Language>) {
    use moonkale_math::{classify, Language, Preference};
    for first in [Language::Latex, Language::Typst] {
        for force in [None, Some(Language::Latex), Some(Language::Typst)] {
            let choice = classify(text, marker, Preference { first, force });
            match marker.or(force) {
                Some(only) => assert_eq!((choice.first, choice.second), (only, None)),
                None => assert_eq!(choice.second, Some(choice.first.other())),
            }
            if let Some(e) = &choice.latex {
                assert!(text.get(e.at.clone()).is_some());
            }
            if let Some(e) = &choice.typst {
                assert!(text.get(e.at.clone()).is_some());
            }
        }
    }
}

/// Assert valid, ordered UTF-8 ranges and the renderer's formula size bound.
pub fn math_delimiters(source: &str) {
    math_find(source);
    math_classify(source, None);
    let protected = moonkale_math::protect(source);
    moonkale_math::restore(&protected.text);
    if !source.contains(moonkale_math::MARK) {
        assert_eq!(moonkale_math::restore(source), source);
    }
    // Normalising keeps every formula, and a second run changes nothing.
    for target in [
        moonkale_math::Target::Dollars,
        moonkale_math::Target::Backslashes,
    ] {
        let out = moonkale_math::normalise(source, target).apply(source);
        assert_eq!(
            moonkale_math::find(&out).len(),
            moonkale_math::find(source).len()
        );
        assert!(moonkale_math::normalise(&out, target).changes.is_empty());
    }
    let mut end = 0;
    for (range, formula) in math::displays(source) {
        assert!(range.start >= end);
        assert!(range.start <= range.end);
        assert!(source.get(range.clone()).is_some());
        assert!(formula.tex.len() <= math::MAX_TEX);
        assert!(formula.display);
        end = range.end;
    }
}

/// Successful parse/serialize/parse must reach a stable representation.
pub fn flow_format(source: &str) {
    if let Ok(flow) = flow::Flow::parse(source) {
        let text = flow.to_json();
        let reparsed = flow::Flow::parse(&text).expect("serialized flow must parse");
        // JSON floating-point parsing can round once; compare stable JSON after
        // reparsing rather than requiring bit identity to the original float.
        assert_eq!(text, reparsed.to_json());
    }
}

// Same bounded hunk model used by the Git and future proposal conflict views.
#[path = "../../packages/ext-api/src/conflict_model.rs"]
pub mod git_conflicts;

#[allow(dead_code)]
#[path = "../../packages/extensions/git/src/everyday_types.rs"]
pub mod everyday_types;
#[path = "../../packages/extensions/git/src/everyday_model.rs"]
pub mod git_everyday;

#[allow(dead_code)]
#[path = "../../packages/extensions/plot/src/model.rs"]
pub mod plot_model;

/// Successful plot spec parse/serialize/parse must reach a stable representation.
pub fn plot_spec(source: &str) {
    if let Ok(spec) = plot_model::PlotFile::parse(source) {
        if let Ok(text) = spec.to_json() {
            let reparsed =
                plot_model::PlotFile::parse(&text).expect("serialized plot spec must parse");
            assert_eq!(text, reparsed.to_json().unwrap());
        }
    }
}

/// Published HTML is rebuilt balanced, without anything that runs, and a second pass changes nothing.
pub fn published_html(source: &str) {
    use moonkale_learning::html::{rebuild, Asked};
    let out = rebuild(source, Asked::default());
    assert_eq!(rebuild(&out, Asked::default()), out);
    let mut open = Vec::new();
    for tag in out.split('<').skip(1) {
        let (tag, _) = tag.split_once('>').expect("every < starts a tag");
        let name = tag.split(' ').next().unwrap_or_default();
        assert!(!["script", "style", "iframe", "object", "img", "input"].contains(&name));
        // values are quoted and have no quotes inside: every other part is outside them
        for outside in tag.split('"').step_by(2) {
            assert!(!outside.trim_start().starts_with("on"));
        }
        match name.strip_prefix('/') {
            Some(name) => assert_eq!(open.pop(), Some(name)),
            None if name == "br" || name == "hr" => {}
            None => open.push(name),
        }
    }
    assert!(open.is_empty());
}
