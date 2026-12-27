//! `Interface::describe` gives each key the kind and label `Interface::node`
//! gives it, for every kind of key, missing ones and repeats included (B-082).
//! The answers feed `run_stored`'s `ids`, which must stay byte for byte the
//! same.

use sophia_hash::Digest;
use sophia_interface::*;
use sophia_store::sqlite::Sqlite;

fn target(i: &Interface<Sqlite>, path: &str) -> Key {
    Key::Content(i.store().resolve(path).unwrap().unwrap().target.digest())
}

#[test]
fn describe_gives_node_s_kind_and_label_for_every_key() {
    let dir = tempfile::tempdir().unwrap();
    let i = Interface::open(Sqlite::open(dir.path().join("s.sqlite")).unwrap(), "daniel").unwrap();
    i.load_sample().unwrap();
    let missing: Digest = "0".repeat(64).parse().unwrap();
    let keys = vec![
        target(&i, "sample.add"),
        target(&i, "sample.ancestor"),
        target(&i, "sample.double"),
        target(&i, "sample.add"),
        Key::Content(missing),
        Key::Derived("ns:sample".into()),
        Key::Derived("ns:".into()),
        Key::Derived("ns:no_such_namespace".into()),
        Key::Derived("name:sample.add".into()),
        Key::Derived("name:no.such.name".into()),
        Key::Derived("lineage:not-hex".into()),
        Key::Derived("lineage:".to_string() + &"0".repeat(64)),
        Key::Derived("settings".into()),
        Key::Derived("unknown:prefix".into()),
    ];

    let described = i.describe(&keys).unwrap();
    assert_eq!(described.len(), keys.len());
    for (key, got) in keys.iter().zip(&described) {
        let from_node = i
            .node(key)
            .map(|n| n.map(|n| (n.kind, n.label)))
            .map_err(|e| format!("{e:?}"));
        let got = got.as_ref().map_err(|e| format!("{e:?}")).cloned();
        assert_eq!(got, from_node, "key {key:?}");
    }
    assert!(described.iter().any(|g| matches!(g, Ok(Some(_)))));
    assert!(described.iter().any(|g| matches!(g, Ok(None))));

    // No keys, no transaction result to speak of.
    assert!(i.describe(&[]).unwrap().is_empty());
}
