//! `Interface::nodes` answers each key exactly as `Interface::node` does, for
//! every kind of key, missing ones and repeats included (B-082). The answers
//! feed `run_stored`'s `ids`, which must stay byte for byte the same.

use sophia_hash::Digest;
use sophia_interface::*;
use sophia_store::sqlite::Sqlite;

fn target(i: &Interface<Sqlite>, path: &str) -> Key {
    Key::Content(i.store().resolve(path).unwrap().unwrap().target.digest())
}

#[test]
fn nodes_answer_each_key_as_node_does() {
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
        Key::Derived("ns:no_such_namespace".into()),
        Key::Derived("name:sample.add".into()),
        Key::Derived("name:no.such.name".into()),
        Key::Derived("lineage:not-hex".into()),
        Key::Derived("unknown:prefix".into()),
    ];

    let batch = i.nodes(&keys).unwrap();
    assert_eq!(batch.len(), keys.len());
    for (key, got) in keys.iter().zip(&batch) {
        let one = i.node(key).map_err(|e| format!("{e:?}"));
        let got = got.as_ref().map_err(|e| format!("{e:?}")).cloned();
        assert_eq!(got, one, "key {key:?}");
    }
    assert!(batch.iter().any(|g| matches!(g, Ok(Some(_)))));
    assert!(batch.iter().any(|g| matches!(g, Ok(None))));

    // No keys, no transaction result to speak of.
    assert!(i.nodes(&[]).unwrap().is_empty());
}
