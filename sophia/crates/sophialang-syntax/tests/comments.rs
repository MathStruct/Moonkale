//! B-041: comments keep their place through printing, in both profiles.

use sophialang_core::{NominalKind, Term, normalise_batch};
use sophialang_syntax::comments::{Anchor, Part, anchors, extract, insert, unkept};
use sophialang_syntax::parser::parse;
use sophialang_syntax::{EmptyEnv, Item, Limits, Profile, ToPrint, parse_text, print};

const TEXT: &str = "\
# above the data
data N::Type
    # no predecessor
    z :: N
    s :: N --> N # one more
end

# above f
# and again
function f(x::N, y::N)::N
    # first
    let a = x
        # second
        let b = y
            # result
            match a::N
                # zero
                z => b
                # the other case
                s(k) => let c = k
                    # its result
                    c
                end
            end
        end
    end
end

layout P
    # across
    x :: N
end
";

/// Items, their printed text in `profile`, and the items read from it.
fn printed(text: &str, profile: &Profile) -> String {
    let (items, _) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let records = normalise_batch(
                &items
                    .iter()
                    .map(|i| i.definition().clone())
                    .collect::<Vec<_>>(),
                &mut Default::default(),
            )
            .unwrap();
            let one = ToPrint {
                name: item.name(),
                def: item.definition(),
                id: Some(records[i].id),
                index: i as u32,
                nominal: item.nominal_kind().is_some(),
            };
            print(&EmptyEnv, "", profile, &[one])
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn comments_round_trip_through_both_profiles() {
    let found = extract(TEXT, Limits::default()).unwrap();
    assert!(found.trailing.is_empty());
    let count: usize = found
        .items
        .iter()
        .flat_map(|i| &i.comments)
        .map(|c| c.lines.len())
        .sum();
    assert_eq!(count, TEXT.matches('#').count(), "{found:#?}");
    let bare: String = TEXT
        .lines()
        .map(|l| l.split('#').next().unwrap().trim_end())
        .filter(|l| !l.is_empty())
        .map(|l| format!("{l}\n"))
        .collect();
    for profile in [Profile::julia(), Profile::built_in("rust").unwrap()] {
        let out = printed(&bare, &profile);
        let with = insert(&out, &found.items);
        let again = extract(&with, Limits::default())
            .unwrap_or_else(|e| panic!("{}: {e:?}\n{with}", profile.name));
        assert_eq!(again, found, "{}:\n{with}", profile.name);
        // Once placed, a second round changes nothing.
        assert_eq!(insert(&out, &again.items), with);
    }
}

#[test]
fn anchors_name_nodes_of_the_elaborated_term() {
    let surface = parse(TEXT, Limits::default()).unwrap();
    let (items, _) = parse_text(&EmptyEnv, "", TEXT, Limits::default()).unwrap();
    let f = surface.iter().position(|i| i.name == "f").unwrap();
    let body = match &items[f].definition().body {
        sophialang_core::Body::Term(t) => t,
        other => panic!("{other:?}"),
    };
    let mut lets = 0;
    for (a, span) in anchors(&surface[f]) {
        if a.part != Part::Body {
            continue;
        }
        let mut t: &Term = body;
        for i in &a.path {
            t = t.children()[*i as usize];
        }
        if TEXT[span.start..span.end].starts_with("let ") {
            assert!(matches!(t, Term::Let { .. }), "{a}: {t:?}");
            lets += 1;
        }
        assert_eq!(a.to_string().parse::<Anchor>(), Ok(a.clone()));
    }
    assert_eq!(lets, 3);
}

#[test]
fn comment_text_stays_a_comment() {
    let text = "const a::N = 1\n";
    let id = "0".repeat(64);
    let hostile = format!("\nconst b::N = 2\r{id}\u{2028}#{id}");
    let found = [sophialang_syntax::comments::ItemComments {
        item: "a".into(),
        comments: vec![sophialang_syntax::comments::Comment {
            anchor: Anchor::definition(),
            lines: vec![hostile, id.clone(), format!("!{id}")],
        }],
    }];
    let with = insert(text, &found);
    assert!(
        with.lines()
            .all(|l| l.starts_with('#') || l == "const a::N = 1"),
        "{with}"
    );
    assert_eq!(parse(&with, Limits::default()).unwrap().len(), 1);
}

#[test]
fn remarks_of_sophia_are_not_taken() {
    let text = "#! `g` is left out\n#! its core form\n# mine\nconst a::N = 1\n// after\n";
    let found = extract(text, Limits::default()).unwrap();
    assert_eq!(found.items[0].comments[0].lines, [" mine"]);
    // A remark someone else wrote is reported.
    let written = "#! `g` is left out\n#! its core form\n";
    assert!(unkept(text, written).is_empty());
    assert_eq!(unkept(&format!("{text}#! new\n"), written).len(), 1);
    // Rust's `//!` is an ordinary comment.
    let rust = extract("//! kept\nconst a::N = 1\n", Limits::default()).unwrap();
    assert_eq!(rust.items[0].comments[0].lines, ["! kept"]);
    assert_eq!(found.trailing, [" after"]);
}

/// Wherever a comment is written, it is kept, and after one printing it
/// stays where it is.
#[test]
fn a_comment_anywhere_is_kept_and_settles() {
    let bare: String = TEXT
        .lines()
        .map(|l| l.split('#').next().unwrap().trim_end())
        .filter(|l| !l.is_empty())
        .map(|l| format!("{l}\n"))
        .collect();
    let rest = "rule r(X, Y) = path(X, Y) :- edge(X, Z), path(Z, Y)\n\
                const g::(Nat -> Nat) = (x::Nat) -> let y = x\n    y\nend\n";
    let text = format!("{bare}{rest}");
    let rows: Vec<&str> = text.lines().collect();
    for profile in [Profile::julia(), Profile::built_in("rust").unwrap()] {
        let out = printed(&text, &profile);
        for at in 0..=rows.len() {
            for trailing in [false, true] {
                let mut with = rows.clone();
                let line;
                if trailing {
                    if at == rows.len() {
                        continue;
                    }
                    line = format!("{} # here", rows[at]);
                    with[at] = &line;
                } else {
                    with.insert(at, "# here");
                }
                let with = format!("{}\n", with.join("\n"));
                let Ok(found) = extract(&with, Limits::default()) else {
                    continue; // a place where no line break may be
                };
                if found.items.is_empty() {
                    assert_eq!(found.trailing, [" here"], "{with}");
                    continue;
                }
                let one = insert(&out, &found.items);
                let settled =
                    extract(&one, Limits::default()).unwrap_or_else(|e| panic!("{e:?}\n{one}"));
                assert_eq!(settled.items.len(), 1, "{with}\n{one}");
                assert_eq!(settled.items[0].item, found.items[0].item, "{with}\n{one}");
                let two = insert(&out, &settled.items);
                assert_eq!(extract(&two, Limits::default()).unwrap(), settled, "{one}");
                assert_eq!(one.matches("# here").count(), 1, "{one}");
            }
        }
    }
}

#[test]
fn a_struct_round_trips_and_names_its_match_case() {
    let text = "struct Circle\n    # the radius\n    r::Float64\nend\n\nfunction radius(c::Circle)::Float64\n    match c :: Circle\n        Circle(r) => r\n    end\nend\n";
    let (items, warnings) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(items[0].nominal_kind(), Some(NominalKind::Struct));
    let wrong = text.replace("Circle(r) =>", "Square(r) =>");
    let errors = parse_text(&EmptyEnv, "", &wrong, Limits::default()).unwrap_err();
    assert!(errors[0].message.contains("Square"), "{errors:?}");
}

#[test]
fn a_struct_prints_and_reads_in_both_profiles() {
    let text = "struct P\n    a::Int64\n    b::Bool\nend\n";
    let (items, _) = parse_text(&EmptyEnv, "", text, Limits::default()).unwrap();
    for profile in [Profile::julia(), Profile::built_in("rust").unwrap()] {
        let out = printed(text, &profile);
        assert!(out.starts_with("struct P"), "{out}");
        let (again, _) = parse_text(&EmptyEnv, "", &out, Limits::default()).unwrap();
        assert_eq!(again, items, "{}:\n{out}", profile.name);
    }
}
