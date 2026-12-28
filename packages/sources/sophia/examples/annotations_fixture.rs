//! Seed an authored store with annotations for the browser test
//! `graph-annotations` (WP-19): a checked proof of `sample.add` that a later
//! version leaves behind, a claim on the new version, and a failed check.
use sophia_interface::{Interface, Key};
use sophia_store::{sqlite::Sqlite, Annotation};

fn main() {
    let path = std::env::args().nth(1).expect("fixture path");
    let i = Interface::open(Sqlite::open(path).unwrap(), "moonkale").unwrap();
    i.load_sample().unwrap();
    let digest = |name: &str| {
        let found = i.store().resolve(name).unwrap().unwrap();
        found.target.digest()
    };
    let annotation = |kind: &str, on: &str, status: &str, by: (&str, &str)| {
        let mut a = Annotation::new(
            kind,
            vec![digest(on)],
            format!("{kind} of {on}").into_bytes(),
            Some(by),
        );
        a.status = status.into();
        i.store().annotate(&a).unwrap();
    };
    annotation("proof", "sample.add", "checked", ("kernel", "3"));
    annotation("check-failed", "sample.even", "failed", ("kernel", "3"));
    let (source, token) = i.fetch_text(&Key::name("sample.add")).unwrap();
    let changed = source.replace("zero => ", "zero => succ(zero) + ");
    assert_ne!(changed, source, "{source}");
    i.write_text(&Key::name("sample.add"), token, &changed)
        .unwrap();
    annotation("doc", "sample.add", "asserted", ("ann", "1"));
}
