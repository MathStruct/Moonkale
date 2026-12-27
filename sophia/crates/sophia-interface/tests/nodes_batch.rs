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

/// Annotations, the claim on an annotation, and one whose subject was then
/// replaced by a later version (the label says "earlier version"): `describe`
/// gives each one's kind and label as `node` does.
#[test]
fn describe_gives_node_s_kind_and_label_for_annotations() {
    let dir = tempfile::tempdir().unwrap();
    let i = Interface::open(Sqlite::open(dir.path().join("s.sqlite")).unwrap(), "daniel").unwrap();
    i.load_sample().unwrap();
    let add = target(&i, "sample.add");
    let add_digest = match add {
        Key::Content(d) => d,
        _ => unreachable!(),
    };
    let mut proof = sophia_store::Annotation::new(
        "proof",
        vec![add_digest],
        b"certificate".to_vec(),
        Some(("kernel", "3")),
    );
    let claim = sophia_store::Annotation::new(
        "doc",
        vec![add_digest],
        b"adds".to_vec(),
        Some(("ann", "1")),
    );
    proof.status = "checked".into();
    let mut about = sophia_store::Annotation::new("note", vec![claim.id], Vec::new(), None);
    about.status = String::new();
    i.store()
        .annotate_many(&[proof.clone(), claim.clone(), about.clone()])
        .unwrap();
    let annotations = [
        Key::Content(proof.id),
        Key::Content(claim.id),
        Key::Content(about.id),
    ];

    let check = |keys: &[Key]| {
        let described = i.describe(keys).unwrap();
        for (key, got) in keys.iter().zip(&described) {
            let from_node = i
                .node(key)
                .map(|n| n.map(|n| (n.kind, n.label)))
                .map_err(|e| format!("{e:?}"));
            let got = got.as_ref().map_err(|e| format!("{e:?}")).cloned();
            assert_eq!(got, from_node, "key {key:?}");
        }
    };
    check(&annotations);

    // A new version of `add` takes its name: the proof's subject is replaced.
    let (source, token) = i.fetch_text(&Key::name("sample.add")).unwrap();
    let changed = source.replace("zero => ", "zero => succ(zero) + ");
    assert_ne!(changed, source, "{source}");
    i.write_text(&Key::name("sample.add"), token, &changed)
        .unwrap();
    check(&annotations);
    let described = i.describe(&annotations).unwrap();
    let (_, label) = described[0].as_ref().unwrap().clone().unwrap();
    assert!(label.contains("earlier version"), "{label}");
}
