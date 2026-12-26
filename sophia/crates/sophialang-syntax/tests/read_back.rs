//! The printer's check of itself (B-110): faults it must catch, and texts it
//! must let through.

use std::sync::atomic::{AtomicUsize, Ordering};

use sophia_hash::Digest;
use sophialang_core::samples::{builtin, program};
use sophialang_core::*;
use sophialang_syntax::*;

fn int64() -> Term {
    Term::Nominal(builtin("Int64"))
}

fn item<'a>(name: &'a str, def: &'a Definition) -> ToPrint<'a> {
    ToPrint {
        name,
        def,
        id: Some(normalise_one(def).unwrap().id),
        index: 0,
        relation: false,
    }
}

/// Whether a text defines nothing, in the only sense that counts: the parser's.
fn defines_nothing(text: &str) -> bool {
    parse_text(&EmptyEnv, "", text, Limits::default()).is_ok_and(|(items, _)| items.is_empty())
}

#[test]
fn a_wrong_text_is_caught() {
    let def = Definition::constant(int64(), Term::Lit(Lit::Int64(1)));
    let items = [item("one", &def)];
    let good = print(&EmptyEnv, "", &Profile::julia(), &items);
    let check = |text: &str| read_back(&EmptyEnv, "", &items, text);
    assert_eq!(check(&good), Ok(()));
    assert_eq!(
        check(&good.replace('1', "2")),
        Err(ReadBackError::Changed("one".into()))
    );
    assert_eq!(
        check(&good.replace("one", "two")),
        Err(ReadBackError::Name {
            expected: "one".into(),
            found: "two".into()
        })
    );
    assert_eq!(
        check(""),
        Err(ReadBackError::Count {
            expected: 1,
            found: 0
        })
    );
    assert!(matches!(
        check("const one::Int64 = ("),
        Err(ReadBackError::NotRead(_))
    ));
    assert_eq!(
        check("relation one :: Int64"),
        Err(ReadBackError::Kind("one".into()))
    );
}

/// Names a data type's constructors differently each time it is asked, so
/// the printer writes a name that the reader finds at another index.
struct Shifting(AtomicUsize);

const DATA: Digest = Digest([7; 32]);

impl Env for Shifting {
    fn lookup(&self, path: &str) -> Option<Found> {
        (path == "T").then_some(Found::Content(DATA))
    }
    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        let turn = self.0.fetch_add(1, Ordering::Relaxed);
        let mut names = vec!["a".to_string(), "b".to_string()];
        names.rotate_left(turn % 2);
        (*data == DATA).then_some(names)
    }
    fn names_of(&self, target: &Digest) -> Vec<String> {
        (*target == DATA).then(|| "T".into()).into_iter().collect()
    }
}

#[test]
fn a_broken_printer_gives_a_marked_core_form() {
    let def = Definition::constant(
        Term::Ref(DATA),
        Term::Con {
            ty: Box::new(Term::Ref(DATA)),
            index: 0,
        },
    );
    // Whichever way the calls fall, one of the two starts shows the fault.
    let caught: Vec<Checked> = (0..2)
        .map(|start| {
            print_checked(
                &Shifting(AtomicUsize::new(start)),
                "",
                &Profile::julia(),
                &[item("c", &def)],
            )
        })
        .filter(|c| c.mismatch.is_some())
        .collect();
    assert!(!caught.is_empty());
    for c in caught {
        assert_eq!(c.mismatch, Some(ReadBackError::Changed("c".into())));
        assert!(
            c.text.lines().all(|l| l.starts_with("#! ")),
            "all of it is comments:\n{}",
            c.text
        );
        assert!(c.text.contains("Read-only") && c.text.contains("c = "));
        assert!(defines_nothing(&c.text));
    }
}

#[test]
fn a_name_no_text_spells_is_caught() {
    let def = Definition::constant(int64(), Term::Lit(Lit::Int64(1)));
    let c = print_checked(
        &EmptyEnv,
        "",
        &Profile::julia(),
        &[item("two words\nconst x::Int64 = 1", &def)],
    );
    assert!(c.mismatch.is_some());
    assert!(defines_nothing(&c.text), "{}", c.text);
}

/// `lib.f` exists; so does the data type of [`Shifting`]'s id, with one constructor.
struct Later;

impl Env for Later {
    fn lookup(&self, path: &str) -> Option<Found> {
        match path {
            "lib.f" => Some(Found::Content(Digest([9; 32]))),
            "lib.T" => Some(Found::Content(DATA)),
            _ => None,
        }
    }
    fn constructors(&self, data: &Digest) -> Option<Vec<String>> {
        (*data == DATA).then(|| vec!["a".into()])
    }
    fn names_of(&self, _: &Digest) -> Vec<String> {
        vec![]
    }
}

#[test]
fn an_unresolved_name_that_resolves_by_now_passes() {
    let name = |p: &[&str]| Term::Unresolved(p.iter().map(|s| s.to_string()).collect());
    for value in [
        name(&["f"]),
        name(&["T", "a"]),
        // The definition's own name: it reads as a recursive reference.
        name(&["c"]),
        name(&["Int64"]),
        // Under a binder of the same name, where the text says `@unresolved`.
        Term::app(name(&["f"]), [Term::lam("f", name(&["f"]))]),
        name(&["still", "missing"]),
    ] {
        let def = Definition::constant(int64(), value);
        let c = print_checked(&Later, "lib", &Profile::julia(), &[item("c", &def)]);
        assert_eq!(c.mismatch, None, "{}", c.text);
    }
    // But not as something it does not resolve to.
    let def = Definition::constant(int64(), name(&["f"]));
    assert_eq!(
        read_back(&Later, "lib", &[item("c", &def)], "const c::Int64 = 1"),
        Err(ReadBackError::Changed("c".into()))
    );
}

#[test]
fn a_group_needs_its_ids_and_a_relation_does_not() {
    let (names, defs): (Vec<_>, Vec<Definition>) = program().into_iter().unzip();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    let mut group: Vec<_> = names
        .iter()
        .zip(&records)
        .filter(|(n, _)| **n == "sample.even" || **n == "sample.odd")
        .map(|(n, r)| (n.rsplit('.').next().unwrap(), r, definition_of(r).unwrap()))
        .collect();
    assert_eq!(group.len(), 2);
    group.sort_by_key(|(_, r, _)| r.index);
    for reversed in [false, true] {
        if reversed {
            group.reverse();
        }
        for with_ids in [true, false] {
            let items: Vec<ToPrint> = group
                .iter()
                .map(|(n, r, def)| ToPrint {
                    name: n,
                    def,
                    id: with_ids.then_some(r.id),
                    index: r.index,
                    relation: false,
                })
                .collect();
            let c = print_checked(&EmptyEnv, "sample", &Profile::julia(), &items);
            // Without ids the printer writes `@member(k)`, which a text cannot
            // define: caught, not shown.
            assert_eq!(c.mismatch.is_none(), with_ids, "{}", c.text);
        }
    }
    let signature = Definition {
        kind: Kind::Relation,
        ty: Some(Term::arrow(int64(), Term::Prop)),
        body: Body::None,
    };
    let c = print_checked(
        &EmptyEnv,
        "",
        &Profile::julia(),
        &[ToPrint {
            name: "even",
            def: &signature,
            id: None,
            index: 0,
            relation: true,
        }],
    );
    assert_eq!(c.mismatch, None, "{}", c.text);
}

#[test]
fn a_display_only_profile_is_not_checked() {
    let def = Definition::constant(int64(), Term::Lit(Lit::Int64(1)));
    for p in ["python", "core"] {
        let p = Profile::built_in(p).unwrap();
        let items = [item("one", &def)];
        let c = print_checked(&EmptyEnv, "", &p, &items);
        assert_eq!(c.mismatch, None);
        assert_eq!(c.text, print(&EmptyEnv, "", &p, &items));
    }
}

/// More text than a user may send, and deeper than a call stack allows.
#[test]
fn size_and_depth_are_no_mismatch() {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut t = Term::Lit(Lit::Int64(0));
            for _ in 0..100_000 {
                t = Term::app(
                    Term::Nominal(builtin("+")),
                    [t, Term::Lit(Lit::Int64(i64::MAX))],
                );
            }
            let def = Definition::constant(int64(), t);
            let c = print_checked(&EmptyEnv, "", &Profile::julia(), &[item("deep", &def)]);
            assert!(c.text.len() > Limits::default().max_bytes);
            assert_eq!(c.mismatch, None);
        })
        .unwrap()
        .join()
        .unwrap();
}
