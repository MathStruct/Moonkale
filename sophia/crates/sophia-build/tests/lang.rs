//! `sophia/lang/`, the committed sophialang source, builds (SPEC-012
//! acceptance 7). CI runs this for every change there.

use std::path::Path;

use sophia_build::Tree;
use sophia_interface::Interface;
use sophia_store::Store;
use sophia_store::sqlite::Sqlite;
use sophialang_core::{normalise_batch, samples};

#[test]
fn the_committed_source_builds() {
    let lang = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang");
    let plan = Tree::read(&lang)
        .and_then(|t| t.plan())
        .unwrap_or_else(|e| panic!("{e}"));
    let ids = plan.ids();
    // `@index` is written and read only for the pinned type (B-042).
    let index = ids
        .get(sophialang_syntax::INDEX_TYPE)
        .expect("std/index.sph");
    assert!(
        sophialang_syntax::is_index_type(index),
        "`std.index.Index` has another content id than `INDEX_ID` in \
         sophialang-syntax/src/resolve.rs: set that constant to {} if the \
         change is meant (existing `@index` text then means the new type)",
        index.to_hex()
    );
    // Types are checked. Open are the hole of the sample, and the calls of
    // an operator's method, which the checker does not type yet (B-131).
    let open: Vec<String> = plan.undecided.iter().map(|e| e.to_string()).collect();
    let dispatched =
        |e: &String| e.starts_with("std/index.sph:") && e.ends_with("needs dispatch (B-131)");
    assert!(
        matches!(&open[..], [e, rest @ ..] if e.ends_with("`sample.todo`: a hole")
            && rest.len() == 3 && rest.iter().all(dispatched)),
        "{open:#?}"
    );

    // The sample is the Rust one. Relations get their ids from their full
    // names here, so `parent` and `ancestor`, and what mentions them, differ.
    let (names, defs): (Vec<_>, Vec<_>) = samples::program().into_iter().unzip();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    let mut same = 0;
    for (name, r) in names.iter().zip(&records) {
        match *name {
            "sample.parent_sig" | "sample.ancestor_sig" | "sample.norm" => {
                assert!(!ids.contains_key(*name), "{name}: update the comment");
            }
            "sample.ancestor_base" | "sample.ancestor_step" => {
                assert!(ids.contains_key(*name), "{name} is missing");
            }
            _ => {
                assert_eq!(ids.get(*name), Some(&r.id), "{name}");
                same += 1;
            }
        }
    }
    assert_eq!(same, names.len() - 5);

    // The tests written in sophialang run.
    let tests = plan.run_tests(Default::default());
    assert!(tests.iter().any(|t| t.name == "std.bool.not_true"));
    let bad: Vec<_> = tests.iter().filter(|t| t.problem.is_some()).collect();
    assert!(bad.is_empty(), "{bad:#?}");

    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("s");
    let store = Store::new(Sqlite::open(&file).unwrap());
    let report = plan.write(&store).unwrap();
    assert_eq!(report.store.added.len(), ids.len());

    drop(store);

    // Every definition's text reads back.
    let i = Interface::open(Sqlite::open(&file).unwrap(), "ci").unwrap();
    for ns in ["sample", "std.bool", "std.list", "std.nat", "std.option"] {
        let e = i.export(ns).unwrap();
        assert_eq!(e.left_out, [], "{ns}");
        assert!(!e.spans.is_empty(), "{ns}");
    }
}

/// The `logdet` of the ladder to Lenticulum, printed from a store and built
/// again, is the same definitions.
#[test]
fn the_logdet_reads_back_from_a_store() {
    const NS: &str = "lenticulum.small_cholesky";
    const FILE: &str = "lenticulum/small_cholesky.sph";
    let lang = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang");
    let mut tree = Tree::read(&lang).unwrap_or_else(|e| panic!("{e}"));
    let plan = tree.plan().unwrap_or_else(|e| panic!("{e}"));

    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("s");
    plan.write(&Store::new(Sqlite::open(&file).unwrap()))
        .unwrap();
    let i = Interface::open(Sqlite::open(&file).unwrap(), "ci").unwrap();
    let e = i.export(NS).unwrap();
    assert_eq!(e.left_out, []);
    assert_eq!(e.aliases, []);
    drop(i);

    // The file as the store prints it, among the other files as they are.
    let text = format!("namespace {NS}\n\n{}", e.text);
    let old = tree.files.insert(FILE.into(), text.clone());
    assert!(old.is_some(), "{FILE} is not among the files");
    let again = tree.plan().unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(again.ids(), plan.ids(), "{text}");
    // A struct keeps its id when its fields change; its layout is a member,
    // which the store compares too.
    let report = again
        .write(&Store::new(Sqlite::open(&file).unwrap()))
        .unwrap()
        .store;
    assert!(report.added.is_empty(), "{:?}", report.added);
    assert!(report.changed.is_empty(), "{:?}", report.changed);
    assert_eq!(report.members_changed, 0, "{text}");
    let bad: Vec<_> = again
        .run_tests(Default::default())
        .into_iter()
        .filter(|t| t.problem.is_some())
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    println!("{text}");
}
