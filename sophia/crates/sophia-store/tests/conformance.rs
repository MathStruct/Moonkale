//! The conformance suite (SPEC-001 §13): the same tests on every backend.

use sophia_hash::Record;
use sophia_store::*;
use sophialang_core::samples::{builtin, program};
use sophialang_core::{Definition, Term, normalise_batch, normalise_one};

fn sample() -> (Vec<&'static str>, Vec<Record>) {
    let (names, defs): (Vec<_>, Vec<Definition>) = program().into_iter().unzip();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    (names, records)
}

fn populated<B: Backend>(store: &Store<B>) -> (Vec<&'static str>, Vec<Record>) {
    let (names, records) = sample();
    let named: Vec<(String, usize, Visibility)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.to_string(), i, Visibility::Public))
        .collect();
    store.add(&records, &named).unwrap();
    (names, records)
}

fn add_one_more(n: i64) -> Record {
    normalise_one(&Definition::constant(
        Term::Nominal(builtin("Int64")),
        Term::Lit(sophialang_core::Lit::Int64(n)),
    ))
    .unwrap()
}

fn re_putting_writes_nothing<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let seq = s.last_seq().unwrap();
    assert_eq!(s.put_records(&records).unwrap(), 0);
    assert_eq!(s.last_seq().unwrap(), seq);
    let count = s.read(|tx| tx.record_count()).unwrap();
    // The two relation signatures share content.
    assert_eq!(count as usize, records.len() - 1);
}

fn records_round_trip_and_verify<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    for r in &records {
        assert_eq!(s.record(&r.id).unwrap().as_ref(), Some(r));
        assert_eq!(s.verify(&r.id).unwrap(), Verification::Valid, "{}", r.kind);
    }
}

fn names_resolve_and_list<B: Backend>(s: Store<B>) {
    let (names, records) = populated(&s);
    let e = s.resolve("sample.add").unwrap().unwrap();
    assert_eq!(e.target, Target::Content(records[1].id));
    let all = s.read(|tx| tx.names_under("sample", 100)).unwrap();
    assert_eq!(all.len(), names.len());
    assert!(all.windows(2).all(|w| w[0].path < w[1].path));
    let every = s.read(|tx| tx.names_under("", usize::MAX)).unwrap();
    assert_eq!(
        every.len(),
        names.len(),
        "an unlimited listing from the empty prefix works"
    );
    let ids = s.read(|tx| tx.records_of_kind(None, usize::MAX)).unwrap();
    assert_eq!(ids.len(), records.len() - 1);
    assert_eq!(
        s.read(|tx| tx.records_of_kind(Some("method"), usize::MAX))
            .unwrap()
            .len(),
        7
    );
    assert!(s.meta_prefix("").is_ok());
    let none = s.read(|tx| tx.names_under("samp", 100)).unwrap();
    assert!(none.is_empty(), "prefix is by segment, not by characters");
    let of = s.read(|tx| tx.names_of(&records[6].id)).unwrap();
    assert_eq!(
        of.len(),
        2,
        "the two relation signatures are one definition"
    );
}

fn duplicate_names_are_refused<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let r = s.add(
        &records[..1],
        &[("sample.add".into(), 0, Visibility::Public)],
    );
    assert!(matches!(r, Err(StoreError::NameExists(_))));
    assert!(matches!(
        s.add(&records[..1], &[("bad path".into(), 0, Visibility::Public)]),
        Err(StoreError::InvalidPath { .. })
    ));
}

fn rename_keeps_content_and_lineage<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let before = s.resolve("sample.double").unwrap().unwrap();
    let seq = s
        .rename("sample.double", "sample.twice", Some(before.seq))
        .unwrap();
    assert!(s.resolve("sample.double").unwrap().is_none());
    let after = s.resolve("sample.twice").unwrap().unwrap();
    assert_eq!(after.target, Target::Content(records[11].id));
    assert_eq!(after.seq, seq);
    let lineages = s.read(|tx| tx.lineages_of(&records[11].id)).unwrap();
    assert_eq!(lineages, vec![records[11].id]);
}

fn update_moves_name_extends_lineage_reports_dependants<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let name = s.resolve("sample.two").unwrap().unwrap();
    let new = add_one_more(2);
    let rep = s
        .update("sample.two", std::slice::from_ref(&new), 0, name.seq)
        .unwrap();
    assert!(!rep.unchanged);
    assert_eq!(rep.old, Target::Content(records[15].id));
    assert_eq!(
        s.resolve("sample.two").unwrap().unwrap().target,
        Target::Content(new.id)
    );
    let lin = s.read(|tx| tx.lineage(&records[15].id)).unwrap();
    assert_eq!(lin.len(), 2);
    assert_eq!(lin[1].id, new.id);
    assert_eq!(lin[1].supersedes, Some(records[15].id));

    // Updating add reports its dependants (the test) as still using the old add.
    let add = s.resolve("sample.add").unwrap().unwrap();
    let rep = s
        .update("sample.add", &[add_one_more(7)], 0, add.seq)
        .unwrap();
    assert_eq!(rep.dependants_of_old, vec![records[10].id]);
}

fn update_is_optimistic_and_reingest_is_a_noop<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let name = s.resolve("sample.two").unwrap().unwrap();
    let r = s.update("sample.two", &[add_one_more(1)], 0, name.seq + 99);
    assert!(matches!(r, Err(StoreError::Conflict { .. })));
    let seq = s.last_seq().unwrap();
    let rep = s
        .update("sample.two", &records[15..16], 0, name.seq)
        .unwrap();
    assert!(rep.unchanged);
    assert_eq!(rep.seq, name.seq);
    assert_eq!(s.last_seq().unwrap(), seq, "a no-op writes nothing");
}

fn recursive_groups_share_a_component<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let comp = s.read(|tx| tx.component(&records[2].component)).unwrap();
    assert_eq!(comp.len(), 2);
    assert!(comp[0].index <= comp[1].index);
}

fn incomplete_definitions_store<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let r = s.record(&records[4].id).unwrap().unwrap();
    assert_eq!(r.status, sophia_hash::Status::Incomplete);
}

fn methods_change_no_ids_and_stale_facts<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let plus = s
        .new_nominal("sophialang", "generic", "sample.plus")
        .unwrap();
    assert_eq!(
        s.resolve("sample.plus").unwrap().unwrap().target,
        Target::Nominal(plus)
    );
    let v0 = s.relation_version(&plus).unwrap();
    s.add_method(&plus, &records[11].id).unwrap();
    let v1 = s.relation_version(&plus).unwrap();
    assert!(v1 > v0);
    assert_eq!(s.methods(&plus).unwrap(), vec![records[11].id]);

    let fact = Fact::new(
        "test-result",
        records[10].id,
        b"pass".to_vec(),
        ("sophia-test", "0"),
        vec![
            Input::Content(records[10].id),
            Input::Relation {
                nominal: plus,
                version: v1,
            },
        ],
        1,
    );
    s.record_fact(&fact).unwrap();
    assert!(
        !s.is_stale(&fact).unwrap(),
        "a cached result is reused while nothing changed"
    );
    assert_eq!(
        s.read(|tx| tx.facts_of(&records[10].id)).unwrap(),
        vec![fact.clone()]
    );

    s.add_method(&plus, &records[1].id).unwrap();
    assert!(
        s.is_stale(&fact).unwrap(),
        "a new method makes the fact stale"
    );
    assert_eq!(
        s.record(&records[11].id).unwrap().unwrap().id,
        records[11].id,
        "no definition changed"
    );

    s.remove_method(&plus, &records[1].id).unwrap();
    assert_eq!(s.methods(&plus).unwrap(), vec![records[11].id]);
}

fn annotations_attach_to_subjects<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let a = Annotation::new(
        "doc",
        vec![records[1].id],
        b"Adds two naturals.".to_vec(),
        None,
    );
    s.annotate(&a).unwrap();
    let p = Annotation::new(
        "proves:memory",
        vec![records[12].id],
        b"evidence".to_vec(),
        Some(("sophia-own", "0")),
    );
    s.annotate(&p).unwrap();
    assert_eq!(
        s.read(|tx| tx.annotations_of(&records[1].id)).unwrap(),
        vec![a.clone()]
    );
    assert_eq!(
        s.read(|tx| tx.annotations_of(&records[12].id)).unwrap(),
        vec![p.clone()]
    );
    // By id, also with several subjects or none (Gemini's S-BUG-02: the SQL
    // backends found an annotation only through a subject).
    let eq = Annotation::new(
        "equivalence",
        vec![records[1].id, records[12].id],
        b"".to_vec(),
        None,
    );
    let bare = Annotation::new("comment", vec![], b"about nothing yet".to_vec(), None);
    s.annotate_many(&[eq.clone(), bare.clone()]).unwrap();
    for x in [&a, &p, &eq, &bare] {
        assert_eq!(
            s.read(|tx| tx.annotation(&x.id)).unwrap().as_ref(),
            Some(x),
            "{}",
            x.kind
        );
    }
    assert_eq!(s.read(|tx| tx.annotation(&records[1].id)).unwrap(), None);
}

fn changes_since_pages_through_the_log<B: Backend>(s: Store<B>) {
    let start = s.last_seq().unwrap();
    populated(&s);
    let mut seen = Vec::new();
    let mut at = start;
    loop {
        let c = s.changes_since(at, 7).unwrap();
        seen.extend(c.entries.iter().map(|e| e.seq));
        at = c.next;
        if !c.more {
            break;
        }
    }
    let last = s.last_seq().unwrap();
    assert_eq!(seen, ((start + 1)..=last).collect::<Vec<_>>());
    let ops: Vec<LogOp> = s
        .changes_since(start, 1000)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.op)
        .collect();
    assert!(ops.contains(&LogOp::AddDefinition) && ops.contains(&LogOp::AddName));
}

fn meta_round_trips<B: Backend>(s: Store<B>) {
    assert_eq!(s.meta("k").unwrap(), None);
    s.set_meta("k", b"v1").unwrap();
    s.set_meta("k", b"v2").unwrap();
    assert_eq!(s.meta("k").unwrap(), Some(b"v2".to_vec()));
}

fn failed_writes_roll_back<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let seq = s.last_seq().unwrap();
    // The second name collides: the whole call must leave no trace.
    let r = s.add(
        &[add_one_more(42)],
        &[
            ("fresh.name".into(), 0, Visibility::Public),
            ("sample.add".into(), 0, Visibility::Public),
        ],
    );
    assert!(r.is_err());
    assert_eq!(s.last_seq().unwrap(), seq);
    assert!(s.resolve("fresh.name").unwrap().is_none());
    assert!(s.record(&add_one_more(42).id).unwrap().is_none());
    let _ = records;
}

/// SP-012: the same content under another kind is refused, and nothing of
/// the batch is written.
fn kinds_follow_from_content<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let seq = s.last_seq().unwrap();
    let mut other = records[0].clone();
    other.kind = format!("{}-as-role", other.kind);
    let fresh = add_one_more(7);
    let err = s.put_records(&[fresh.clone(), other]).unwrap_err();
    assert!(
        matches!(err, sophia_store::StoreError::KindConflict { .. }),
        "{err}"
    );
    assert_eq!(s.last_seq().unwrap(), seq);
    assert!(
        s.record(&fresh.id).unwrap().is_none(),
        "the batch rolled back"
    );
    assert_eq!(s.put_records(&records).unwrap(), 0, "the same kind is fine");
}

/// Paths around a namespace boundary: `!` and `-`-free neighbours that
/// sort before and after `a.b.`, a quoted segment with a dot in it, and an
/// operator name.
const AROUND: [&str; 10] = [
    "a.b",
    "a.b!",
    "a.b.c",
    "a.b.c.d",
    "a.`b.c`",
    "a.`b.c`.d",
    "a.b0",
    "a.`+`",
    "ab.x",
    "a",
];

fn names_from_is_a_range_scan<B: Backend>(s: Store<B>) {
    let (_, records) = sample();
    let named: Vec<(String, usize, Visibility)> = AROUND
        .iter()
        .map(|p| (p.to_string(), 1, Visibility::Public))
        .collect();
    s.add(&records, &named).unwrap();
    let paths = |v: Vec<NameEntry>| v.into_iter().map(|n| n.path).collect::<Vec<_>>();
    let mut under_a: Vec<String> = AROUND
        .iter()
        .filter(|p| p.starts_with("a."))
        .map(|p| p.to_string())
        .collect();
    under_a.sort();
    assert_eq!(
        paths(s.read(|tx| tx.names_from("a.", "", 100)).unwrap()),
        under_a,
        "everything under a., sorted"
    );
    assert_eq!(
        paths(s.read(|tx| tx.names_from("a.", "a.", 2)).unwrap()),
        under_a[..2].to_vec(),
        "the limit holds"
    );
    // Starting again after `a.b.`'s subtree skips it and nothing else.
    let after: Vec<String> = under_a
        .iter()
        .filter(|p| p.as_str() >= "a.b/")
        .cloned()
        .collect();
    assert_eq!(
        paths(s.read(|tx| tx.names_from("a.", "a.b/", 100)).unwrap()),
        after
    );
    assert!(!after.iter().any(|p| p.starts_with("a.b.")));
    assert_eq!(
        s.read(|tx| tx.names_from("", "", usize::MAX))
            .unwrap()
            .len(),
        AROUND.len()
    );
    assert_eq!(
        paths(s.read(|tx| tx.names_from("", "ab", 100)).unwrap()),
        vec!["ab.x".to_string()]
    );
}

/// `names_under` and `meta_prefix` give the same answers on every
/// backend, around namespace boundaries and with non-ASCII keys (Moonkale
/// P-232 rewrote SQLite's as index seeks).
fn prefix_reads_agree<B: Backend>(s: Store<B>) {
    let (_, records) = sample();
    let named: Vec<(String, usize, Visibility)> = AROUND
        .iter()
        .map(|p| (p.to_string(), 1, Visibility::Public))
        .collect();
    s.add(&records, &named).unwrap();
    let paths = |v: Vec<NameEntry>| v.into_iter().map(|n| n.path).collect::<Vec<_>>();
    for prefix in ["", "a", "a.b", "a.`b.c`", "ab", "a.b.c.d", "zz"] {
        let mut want: Vec<String> = AROUND
            .iter()
            .filter(|p| prefix.is_empty() || **p == prefix || p.starts_with(&format!("{prefix}.")))
            .map(|p| p.to_string())
            .collect();
        want.sort();
        assert_eq!(
            paths(s.read(|tx| tx.names_under(prefix, usize::MAX)).unwrap()),
            want,
            "names_under({prefix:?})"
        );
        assert_eq!(
            paths(s.read(|tx| tx.names_under(prefix, 2)).unwrap()),
            want.iter().take(2).cloned().collect::<Vec<_>>(),
            "limit, {prefix:?}"
        );
    }
    let keys = [
        "zz/a",
        "zz/a.b",
        "zz0",
        "zz",
        "zz/é",
        "zz/\u{10FFFF}x",
        "zz/\u{10FFFF}",
        "zy\u{10FFFF}",
        "zz/",
    ];
    for k in keys {
        s.set_meta(k, k.as_bytes()).unwrap();
    }
    for prefix in ["zz/", "zz", "zz/\u{10FFFF}", "zy", "zz/é", "nothing/"] {
        let mut want: Vec<&str> = keys
            .iter()
            .copied()
            .filter(|k| k.starts_with(prefix))
            .collect();
        want.sort();
        let got: Vec<String> = s
            .meta_prefix(prefix)
            .unwrap()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(got, want, "meta_prefix({prefix:?})");
    }
}

/// A two-member recursive group, as stored.
fn group() -> Vec<Record> {
    use sophia_hash::merkle::{component_digest, member_digest};
    let component = component_digest("julia", "moonkale-wp66@7", b"evenodd");
    (0..2)
        .map(|index| Record {
            id: member_digest(&component, index),
            lang: "julia".into(),
            normaliser: "moonkale-wp66@7".into(),
            kind: "function_definition".into(),
            component,
            index,
            component_size: 2,
            bytes: vec![index as u8],
            display: Vec::new(),
            status: sophia_hash::Status::Complete,
            refs: Vec::new(),
            nominal_refs: Vec::new(),
        })
        .collect()
}

/// Issue 26: a member that disagrees with the others on size, normaliser or
/// language, or that repeats an index, is refused.
fn components_agree_with_themselves<B: Backend>(s: Store<B>) {
    let good = group();
    let forge = |f: &dyn Fn(&mut Record)| {
        let mut bad = good.clone();
        f(&mut bad[1]);
        bad
    };
    let cases = [
        ("size", forge(&|r| r.component_size = 99)),
        ("repeated index", forge(&|r| r.index = 0)),
        (
            "normaliser",
            forge(&|r| r.normaliser = "moonkale-wp66@8".into()),
        ),
        ("language", forge(&|r| r.lang = "rust".into())),
    ];
    for (what, bad) in &cases {
        let got = s.put_records(bad);
        assert!(got.is_err(), "writing a forged {what}: {got:?}");
        assert_eq!(s.read(|tx| tx.record_count()).unwrap(), 0, "{what}");
    }
    // What another writer put there is found by `verify`.
    for (what, bad) in &cases {
        s.backend()
            .write(|tx| bad.iter().try_for_each(|r| tx.put_record(r)))
            .unwrap();
        assert_eq!(
            s.verify(&bad[0].id).unwrap(),
            Verification::Invalid,
            "{what}"
        );
        s.backend()
            .write(|tx| bad.iter().try_for_each(|r| tx.remove_record(&r.id)))
            .unwrap();
    }
    s.put_records(&good).unwrap();
    assert!(s.verify(&good[0].id).unwrap().is_ok());
}

/// Issue 33: a log position past every entry gives nothing.
fn the_log_after_the_largest_seq_is_empty<B: Backend>(s: Store<B>) {
    populated(&s);
    for seq in [i64::MAX as u64, 1 << 63, u64::MAX - 1, u64::MAX] {
        let got = s.read(|tx| tx.log_since(seq, 10)).unwrap();
        assert!(got.is_empty(), "after {seq}: {} entries", got.len());
    }
}

/// Issue 33: a limit of nothing gives nothing, for an exact name too.
fn a_limit_of_zero_names_nothing<B: Backend>(s: Store<B>) {
    populated(&s);
    for prefix in ["", "sample", "sample.add"] {
        let got = s.read(|tx| tx.names_under(prefix, 0)).unwrap();
        assert!(got.is_empty(), "{prefix:?}: {got:?}");
    }
}

/// Issue 33: an empty checker is no checker, on every backend.
fn an_empty_checker_is_no_checker<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let a = Annotation::new("proof", vec![records[1].id], b"p".to_vec(), Some(("", "")));
    let seq = s.annotate(&a).unwrap();
    let again = s.annotate_many(std::slice::from_ref(&a)).unwrap();
    assert_eq!(again, seq, "logged once");
    let stored = s.read(|tx| tx.annotation(&a.id)).unwrap().unwrap();
    assert_eq!((stored.checker, stored.checker_version), (None, None));
}

/// Issue 33: a kind holds no NUL, which the key-value backends use to end it.
fn a_kind_holds_no_nul<B: Backend>(s: Store<B>) {
    let mut r = add_one_more(1);
    r.kind = "a\0b".into();
    let got = s.put_records(std::slice::from_ref(&r));
    assert!(
        matches!(got, Err(StoreError::InvalidKind { .. })),
        "{got:?}"
    );
}

/// Issue 33: the direct references are a set, in digest order.
fn refs_are_listed_as_a_set<B: Backend>(s: Store<B>) {
    let (a, b) = (add_one_more(1), add_one_more(2));
    let mut r = add_one_more(3);
    let mut want = vec![a.id, b.id];
    want.sort();
    r.refs = vec![want[1], want[0], want[1]];
    s.put_records(&[a, b, r.clone()]).unwrap();
    assert_eq!(s.read(|tx| tx.refs_of(&r.id)).unwrap(), want);
}

/// Issue 33: one fact is logged once, however it is recorded.
fn a_fact_is_logged_once<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let f = Fact::new(
        "typing",
        records[1].id,
        b"T".to_vec(),
        ("t", "0"),
        vec![],
        1,
    );
    let seq = s.record_fact(&f).unwrap();
    assert_eq!(s.record_fact(&f).unwrap(), seq);
    assert_eq!(s.last_seq().unwrap(), seq);
}

/// Issue 33: an edit moves a definition's name, not a nominal entity's.
fn an_update_leaves_a_nominal_name<B: Backend>(s: Store<B>) {
    let id = s.new_nominal("julia", "generic", "p.f").unwrap();
    let seq = s.resolve("p.f").unwrap().unwrap().seq;
    let got = s.update("p.f", &[add_one_more(1)], 0, seq);
    assert!(
        matches!(got, Err(StoreError::NominalName { .. })),
        "{got:?}"
    );
    assert_eq!(
        s.resolve("p.f").unwrap().unwrap().target,
        Target::Nominal(id)
    );
}

/// SPEC-010 §8: a batch is written whole or not at all, and only if the log
/// is where it was planned from.
fn a_batch_is_all_or_nothing<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let taken = s.resolve("sample.add").unwrap().unwrap();
    let new = add_one_more(7);
    let mut batch = Batch {
        records: vec![new.clone()],
        removes: vec!["sample.double".into()],
        adds: vec![("p.seven".into(), new.id, Visibility::Public)],
        ..Batch::default()
    };
    let at = s.last_seq().unwrap();
    assert!(matches!(
        s.apply_batch(at - 1, &batch),
        Err(StoreError::LogMoved { .. })
    ));
    // The last step fails: nothing before it stays.
    batch
        .adds
        .push(("sample.add".into(), records[0].id, Visibility::Public));
    assert!(matches!(
        s.apply_batch(at, &batch),
        Err(StoreError::NameExists(_))
    ));
    assert_eq!(s.last_seq().unwrap(), at);
    assert!(s.record(&new.id).unwrap().is_none());
    assert!(s.resolve("p.seven").unwrap().is_none());
    assert!(s.resolve("sample.double").unwrap().is_some());

    batch.adds.pop();
    batch.renames = vec![("sample.add".into(), "p.add".into())];
    s.apply_batch(at, &batch).unwrap();
    assert!(s.resolve("sample.double").unwrap().is_none());
    assert_eq!(s.resolve("p.add").unwrap().unwrap().target, taken.target);
    assert_eq!(
        s.resolve("p.seven").unwrap().unwrap().target,
        Target::Content(new.id)
    );
}

/// B-041: comment sets are bounded, newest wins, and an annotation that is
/// not a set is left alone.
fn comment_sets_are_bounded_and_checked<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let target = records[0].id;
    let put = |comments: Comments| {
        let batch = Batch {
            comments: vec![CommentSet {
                name: "sample.add".into(),
                target,
                comments,
            }],
            ..Batch::default()
        };
        s.apply_batch(s.last_seq().unwrap(), &batch).map(|_| ())
    };
    let seq = s.last_seq().unwrap();
    let long = vec![("def".to_string(), vec!["x".repeat(70_000)])];
    assert!(matches!(put(long), Err(StoreError::CommentsTooLarge(_))));
    assert_eq!(s.last_seq().unwrap(), seq);
    s.annotate(&Annotation::new(
        COMMENTS,
        vec![target],
        vec![0xff; 40],
        None,
    ))
    .unwrap();
    assert!(s.comments("sample.add", &target).unwrap().is_empty());
    let one = vec![("def".to_string(), vec![" one".to_string()])];
    for set in [one.clone(), Vec::new(), one.clone()] {
        put(set.clone()).unwrap();
        assert_eq!(s.comments("sample.add", &target).unwrap(), set);
    }
    // Another name of the same content reads them until it has its own.
    assert_eq!(s.comments("sample.other", &target).unwrap(), one);
}

fn dispatch_facts_follow_what_changed<B: Backend>(s: Store<B>) {
    use sophia_store::dispatch::{Ty, decode_dispatch};
    let ty = |t: &str| Ty::parse(t).unwrap();
    // `Circle <: Shape`, and calls of `area` on them.
    let sig = |args: &[&str]| {
        let mut text = format!("tup {}", args.len());
        for a in args {
            text.push(' ');
            text.push_str(a);
        }
        let types = [("Shape", true, vec![]), ("Circle", false, vec!["Shape"])];
        Signature {
            ty: ty(&text),
            types: types
                .into_iter()
                .map(|(n, abstract_, supers)| TypeDecl {
                    name: n.into(),
                    abstract_,
                    supers: supers.into_iter().map(String::from).collect(),
                    parent: None,
                })
                .collect(),
        }
    };
    let (shape, circle) = ("n Shape Shape", "n Circle Circle");
    let records: Vec<Record> = (0..6).map(add_one_more).collect();
    s.put_records(&records).unwrap();
    let [on_shape, on_circle, on_any, both, left, right] =
        [0, 1, 2, 3, 4, 5].map(|i: usize| records[i].id);
    let area = s.new_nominal("julia", "generic", "jl.area").unwrap();
    let call = |args: &[&str]| Call {
        caller: add_one_more(100 + args.len() as i64).id,
        generic: area,
        sig: sig(args),
        invoke: false,
    };
    s.record_signatures(&[
        (on_shape, sig(&[shape])),
        (on_circle, sig(&[circle])),
        (on_any, sig(&["any"])),
        (left, sig(&[circle, shape])),
        (right, sig(&[shape, circle])),
    ])
    .unwrap();
    assert_eq!(s.signature(&on_circle).unwrap(), Some(sig(&[circle])));
    s.add_members(&area, &[on_shape]).unwrap();

    let calls = [call(&[circle]), call(&[shape]), call(&[circle, circle])];
    let (world, facts) = s.record_dispatch(&calls).unwrap();
    let read = |i: usize| decode_dispatch(&facts[i]).unwrap();
    assert_eq!(read(0).call, calls[0]);
    assert_eq!(read(0).world, world);
    assert_eq!(read(0).resolution(), Resolution::One(on_shape));
    assert_eq!(read(2).resolution(), Resolution::NoMethod);
    let stale = |i: usize| s.is_stale(&facts[i]).unwrap();
    let now = || [stale(0), stale(1), stale(2)];
    assert_eq!(now(), [false; 3]);
    // Recording it again writes nothing.
    let seq = s.last_seq().unwrap();
    s.record_dispatch(&calls).unwrap();
    assert_eq!(s.last_seq().unwrap(), seq);

    // Less specific than a method every call already reaches: nothing changes.
    s.add_method(&area, &on_any).unwrap();
    assert_eq!(now(), [false; 3]);
    // More specific for `Circle`, which a call on `Shape` may be too.
    s.add_method(&area, &on_circle).unwrap();
    assert_eq!(now(), [true, true, false]);
    // Back to the table of the facts' world: they hold again.
    s.remove_method(&area, &on_circle).unwrap();
    assert_eq!(now(), [false; 3]);
    // A method no call reached goes: nothing changes. One they reached: stale.
    s.remove_method(&area, &on_any).unwrap();
    assert_eq!(now(), [false; 3]);
    s.remove_method(&area, &on_shape).unwrap();
    assert_eq!(now(), [true, true, false]);

    // Two methods, neither more specific, both applicable.
    s.add_members(&area, &[left, right]).unwrap();
    assert!(stale(2));
    let (_, facts) = s.record_dispatch(&calls[2..]).unwrap();
    let d = decode_dispatch(&facts[0]).unwrap();
    assert_eq!(d.resolution(), Resolution::Ambiguous);
    // A method with no signature may apply to anything.
    s.add_method(&area, &both).unwrap();
    assert!(s.is_stale(&facts[0]).unwrap());

    // Bytes that do not read are stale, never trusted.
    let mut broken = facts[0].clone();
    broken.value.truncate(broken.value.len() / 2);
    assert!(decode_dispatch(&broken).is_none());
    assert!(s.is_stale(&broken).unwrap());
}

/// A struct that gets another parent makes the facts of calls with it stale,
/// though no method of the function changed (B-115).
fn a_new_parent_makes_dispatch_facts_stale<B: Backend>(s: Store<B>) {
    use sophia_store::dispatch::{Ty, decode_dispatch};
    let [on_shape, on_any, a, b] = [0, 1, 2, 3].map(add_one_more);
    let records = [on_shape.clone(), on_any.clone(), a.clone(), b.clone()];
    s.put_records(&records).unwrap();
    let new = |kind: &str, name: &str| s.new_nominal("sophialang", kind, name).unwrap();
    let area = new("generic", "geo.area");
    let shape = new("abstract", "geo.Shape");
    let circle = new("struct", "geo.Circle");
    let square = new("struct", "geo.Square");
    let named = |id: &sophia_hash::Digest| Ty::parse(&format!("n {0} {0}", id.to_hex())).unwrap();
    let decl = |id: &sophia_hash::Digest, abstract_: bool, parent: Option<Ty>| TypeDecl {
        name: id.to_hex(),
        abstract_,
        supers: Vec::new(),
        parent,
    };
    let above = || decl(&shape, true, Some(Ty::Any));
    let on = |id: &sophia_hash::Digest, types: Vec<TypeDecl>| Signature {
        ty: Ty::Tuple(vec![named(id)]),
        types,
    };
    let shapes = on(&shape, vec![above()]);
    let any = Signature {
        ty: Ty::Tuple(vec![Ty::Any]),
        types: Vec::new(),
    };
    s.record_signatures(&[(on_shape.id, shapes.clone()), (on_any.id, any)])
        .unwrap();
    s.add_members(&area, &[on_shape.id, on_any.id]).unwrap();
    let call = |id: &sophia_hash::Digest, parent: Option<Ty>| Call {
        caller: a.id,
        generic: area,
        sig: on(id, vec![above(), decl(id, false, parent)]),
        invoke: false,
    };
    let inside = Some(named(&shape));
    let calls = [call(&circle, inside.clone()), call(&square, inside)];
    let (_, facts) = s.record_dispatch(&calls).unwrap();
    for (f, c) in facts.iter().zip(&calls) {
        let d = decode_dispatch(f).unwrap();
        assert_eq!(d.call, *c);
        assert_eq!(d.resolution(), Resolution::One(on_shape.id));
        assert!(!s.is_stale(f).unwrap());
    }
    // `Circle` gets another layout: only its call has to be looked at again.
    s.add_members(&circle, &[b.id]).unwrap();
    assert!(s.is_stale(&facts[0]).unwrap());
    assert!(!s.is_stale(&facts[1]).unwrap());
    let (_, now) = s.record_dispatch(&[call(&circle, None)]).unwrap();
    let d = decode_dispatch(&now[0]).unwrap();
    assert_eq!(d.resolution(), Resolution::One(on_any.id));
    assert!(!s.is_stale(&now[0]).unwrap());
    // `Shape` too: both calls, and what was known of the method for it.
    s.add_members(&shape, &[b.id]).unwrap();
    assert!(s.is_stale(&facts[1]).unwrap());
    assert_eq!(s.signature(&on_shape.id).unwrap(), None);
    s.record_signatures(&[(on_shape.id, shapes.clone())])
        .unwrap();
    assert_eq!(s.signature(&on_shape.id).unwrap(), Some(shapes));
}

macro_rules! suite {
    ($module:ident, $make:expr) => {
        mod $module {
            use super::*;
            #[allow(unused)]
            fn store() -> (Store<impl Backend>, tempfile::TempDir) {
                let dir = tempfile::tempdir().unwrap();
                let make = $make;
                (Store::new(make(dir.path())), dir)
            }
            suite!(@tests re_putting_writes_nothing, records_round_trip_and_verify, names_resolve_and_list,
                duplicate_names_are_refused, rename_keeps_content_and_lineage,
                update_moves_name_extends_lineage_reports_dependants, update_is_optimistic_and_reingest_is_a_noop,
                recursive_groups_share_a_component, incomplete_definitions_store, methods_change_no_ids_and_stale_facts,
                a_new_parent_makes_dispatch_facts_stale,
                annotations_attach_to_subjects, changes_since_pages_through_the_log, meta_round_trips,
                failed_writes_roll_back, kinds_follow_from_content, names_from_is_a_range_scan, prefix_reads_agree,
                components_agree_with_themselves, the_log_after_the_largest_seq_is_empty,
                a_limit_of_zero_names_nothing, an_empty_checker_is_no_checker, a_kind_holds_no_nul,
                refs_are_listed_as_a_set, a_fact_is_logged_once, comment_sets_are_bounded_and_checked, a_batch_is_all_or_nothing, an_update_leaves_a_nominal_name,
                dispatch_facts_follow_what_changed);
        }
    };
    (@tests $($t:ident),*) => {
        $(#[test] fn $t() { let (s, _d) = store(); super::$t(s); })*
    };
}

suite!(sqlite, |p: &std::path::Path| {
    sophia_store::sqlite::Sqlite::open(p.join("store.sqlite")).unwrap()
});
suite!(redb, |p: &std::path::Path| {
    sophia_store::redb_store::Redb::open(p.join("store.redb")).unwrap()
});
#[cfg(feature = "lmdb")]
suite!(lmdb, |p: &std::path::Path| {
    sophia_store::lmdb_store::Lmdb::open_with_map_size(p.join("store.lmdb"), 1 << 30).unwrap()
});
#[cfg(feature = "duckdb")]
suite!(duckdb, |p: &std::path::Path| {
    sophia_store::duckdb_store::DuckDb::open(p.join("store.duckdb")).unwrap()
});

#[test]
fn sql_queries_are_read_only_and_capped() {
    use sophia_store::query::{QueryLimits, Value};
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(sophia_store::sqlite::Sqlite::open(dir.path().join("q.sqlite")).unwrap());
    populated(&s);
    let db = s.backend();

    let t = db
        .query_readonly(
            "SELECT path, target_id FROM names ORDER BY path",
            QueryLimits::default(),
        )
        .unwrap();
    assert_eq!(t.columns, vec!["path", "target_id"]);
    assert_eq!(t.rows[0][0], Value::Text("sample.CircleLayout".into()));

    let t = db
        .query_readonly(
            "SELECT d.kind, count(*) FROM definitions d JOIN refs r ON r.from_id = d.id GROUP BY d.kind ORDER BY 1",
            QueryLimits::default(),
        )
        .unwrap();
    assert!(!t.rows.is_empty());

    let capped = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_rows: 3,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(capped.rows.len(), 3);
    assert!(capped.truncated);
    // No row cap: `max_rows + 1` must not overflow (Mistral's review of v0.1.9).
    let all = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_rows: usize::MAX,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!all.truncated);
    // Memory (Fable's review, S-3): one value longer than 16 MiB is
    // refused instead of allocated, and the result stops at `max_bytes`.
    let big = db.query_readonly(
        "SELECT length(hex(zeroblob(300000000))) AS n",
        QueryLimits::default(),
    );
    assert!(matches!(big, Err(StoreError::QueryRefused(_))), "{big:?}");
    let small = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_bytes: 100,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        small.truncated && small.rows.len() < all.rows.len(),
        "{} of {}",
        small.rows.len(),
        all.rows.len()
    );

    for bad in [
        "DELETE FROM t_name",
        "SELECT * FROM t_definition",
        "INSERT INTO t_meta VALUES ('a', x'00')",
        "PRAGMA journal_mode",
        "ATTACH DATABASE 'x' AS y",
        "CREATE TABLE z(a)",
    ] {
        assert!(
            matches!(
                db.query_readonly(bad, QueryLimits::default()),
                Err(StoreError::QueryRefused(_))
            ),
            "{bad}"
        );
    }

    let long = db.query_readonly(
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c",
        QueryLimits {
            max_steps_k: 10,
            ..Default::default()
        },
    );
    assert!(long.is_err(), "the step budget aborts runaway queries");

    // The store is still usable afterwards.
    assert!(s.resolve("sample.add").unwrap().is_some());
}

fn settings_are_listed_and_logged<B: Backend>(s: Store<B>) {
    let before = s.last_seq().unwrap();
    let seq = s
        .set_settings(
            "profile/mine",
            &[
                ("profile/mine/kw.function".into(), Some("fn".into())),
                ("profile/mine/blocks".into(), Some("braces".into())),
            ],
        )
        .unwrap();
    assert_eq!(seq, before + 1);
    let rows = s.meta_prefix("profile/mine/").unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        ("profile/mine/blocks".to_string(), b"braces".to_vec())
    );
    s.set_settings("profile/mine", &[("profile/mine/blocks".into(), None)])
        .unwrap();
    assert_eq!(s.meta_prefix("profile/mine/").unwrap().len(), 1);
    assert_eq!(
        s.changes_since(before, 10)
            .unwrap()
            .entries
            .iter()
            .filter(|e| e.op == LogOp::Setting)
            .count(),
        2
    );
    // No limit is `usize::MAX`, not an overflow (Fable's review, S-2).
    let all = s.changes_since(before, usize::MAX).unwrap();
    assert_eq!((all.entries.len(), all.more), (2, false));
    // Settings may not write the store's own keys (S-7).
    let err = s
        .set_settings("x", &[("store/mode".into(), Some("derived".into()))])
        .unwrap_err();
    assert!(matches!(err, StoreError::NotASetting { .. }), "{err}");
    assert!(!s.is_derived().unwrap());
    // A versioned write checks the version in its own transaction (S-14).
    let row = || {
        vec![
            ("settings-version/r".to_string(), Some("1".to_string())),
            ("reader/r/default".to_string(), Some("p".to_string())),
        ]
    };
    s.set_settings_if("reader/r", &row(), "settings-version/r", 0)
        .unwrap();
    let err = s
        .set_settings_if("reader/r", &row(), "settings-version/r", 0)
        .unwrap_err();
    assert!(
        matches!(
            err,
            StoreError::Conflict {
                expected: 0,
                found: 1,
                ..
            }
        ),
        "{err}"
    );
}

mod settings {
    use super::*;
    #[test]
    fn sqlite() {
        let d = tempfile::tempdir().unwrap();
        settings_are_listed_and_logged(Store::new(
            sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap(),
        ));
    }
    #[cfg(feature = "lmdb")]
    #[test]
    fn lmdb() {
        let d = tempfile::tempdir().unwrap();
        settings_are_listed_and_logged(Store::new(
            sophia_store::lmdb_store::Lmdb::open_with_map_size(d.path().join("l"), 1 << 30)
                .unwrap(),
        ));
    }
    #[cfg(feature = "duckdb")]
    #[test]
    fn duckdb() {
        let d = tempfile::tempdir().unwrap();
        settings_are_listed_and_logged(Store::new(
            sophia_store::duckdb_store::DuckDb::open(d.path().join("d")).unwrap(),
        ));
    }
    #[test]
    fn redb() {
        let d = tempfile::tempdir().unwrap();
        settings_are_listed_and_logged(Store::new(
            sophia_store::redb_store::Redb::open(d.path().join("r")).unwrap(),
        ));
    }
}

/// Review demonstration 3 (store level): a method table changes, and an
/// earlier world snapshot still gives the original members.
fn worlds_are_reproducible<B: Backend>(s: Store<B>) {
    let (_, records) = populated(&s);
    let g = s
        .new_nominal("sophialang", "generic", "sample.area")
        .unwrap();
    s.add_method(&g, &records[11].id).unwrap();
    let w1 = s.snapshot_world().unwrap();
    assert_eq!(s.snapshot_world().unwrap(), w1, "same tables, same world");
    s.add_method(&g, &records[1].id).unwrap();
    let w2 = s.snapshot_world().unwrap();
    assert_ne!(w1, w2);
    assert_eq!(s.world_members(&w1, &g).unwrap(), vec![records[11].id]);
    let mut now = s.world_members(&w2, &g).unwrap();
    now.sort();
    let mut expect = vec![records[11].id, records[1].id];
    expect.sort();
    assert_eq!(now, expect);
    s.remove_method(&g, &records[1].id).unwrap();
    assert_eq!(
        s.snapshot_world().unwrap(),
        w1,
        "back to the same tables, back to the same world"
    );
}

mod worlds {
    use super::*;
    #[test]
    fn sqlite() {
        let d = tempfile::tempdir().unwrap();
        worlds_are_reproducible(Store::new(
            sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap(),
        ));
    }
    #[cfg(feature = "lmdb")]
    #[test]
    fn lmdb() {
        let d = tempfile::tempdir().unwrap();
        worlds_are_reproducible(Store::new(
            sophia_store::lmdb_store::Lmdb::open_with_map_size(d.path().join("l"), 1 << 30)
                .unwrap(),
        ));
    }
    #[cfg(feature = "duckdb")]
    #[test]
    fn duckdb() {
        let d = tempfile::tempdir().unwrap();
        worlds_are_reproducible(Store::new(
            sophia_store::duckdb_store::DuckDb::open(d.path().join("d")).unwrap(),
        ));
    }
    #[test]
    fn redb() {
        let d = tempfile::tempdir().unwrap();
        worlds_are_reproducible(Store::new(
            sophia_store::redb_store::Redb::open(d.path().join("r")).unwrap(),
        ));
    }
}

#[cfg(feature = "duckdb")]
#[test]
fn duckdb_queries_are_read_only_capped_and_timed() {
    use sophia_store::query::QueryLimits;
    let dir = tempfile::tempdir().unwrap();
    let s =
        Store::new(sophia_store::duckdb_store::DuckDb::open(dir.path().join("q.duckdb")).unwrap());
    populated(&s);
    let db = s.backend();
    let t = db
        .query_readonly(
            "SELECT kind, count(*) AS n FROM definitions GROUP BY kind ORDER BY kind",
            QueryLimits::default(),
        )
        .unwrap();
    assert_eq!(t.columns, vec!["kind", "n"]);
    assert!(!t.rows.is_empty());
    let capped = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_rows: 3,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(capped.truncated && capped.rows.len() == 3);
    // Memory (Fable's review, S-3): a value over 16 MiB is refused, a
    // query over the memory limit fails, and the result stops at
    // `max_bytes`.
    let big = db.query_readonly("SELECT repeat('x', 20000000) AS s", QueryLimits::default());
    assert!(big.is_err(), "a 20 MB value");
    let huge = db.query_readonly(
        "SELECT length(string_agg(repeat('x', 1000000), '')) FROM range(2000)",
        QueryLimits::default(),
    );
    assert!(
        huge.is_err(),
        "2 GB of strings under a 512 MiB limit: {huge:?}"
    );
    let some = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_bytes: 100,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(some.truncated, "{} rows", some.rows.len());
    // No row cap: `max_rows + 1` must not overflow (Mistral's review of
    // v0.1.9, finding 1), and the timer is stopped on every return path.
    let all = db
        .query_readonly(
            "SELECT * FROM log",
            QueryLimits {
                max_rows: usize::MAX,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(!all.truncated);
    for bad in [
        "DELETE FROM t_name",
        "INSERT INTO t_meta VALUES ('a', 'x')",
        "SELECT 1; DELETE FROM t_name",
        "ATTACH 'x.db' AS y",
        "SELECT * FROM read_csv('/etc/passwd')",
    ] {
        assert!(
            db.query_readonly(bad, QueryLimits::default()).is_err(),
            "{bad}"
        );
    }
    // Only the views, as SQLite's authorizer allows (Gemini's review §5.3).
    for bad in [
        "SELECT * FROM t_meta",
        "SELECT * FROM main.t_meta",
        "SELECT * FROM T_META",
        "SELECT n.path FROM names n JOIN t_definition d ON d.id = n.target_id",
        "SELECT (SELECT count(*) FROM t_meta) FROM names",
        "SELECT * FROM names WHERE path IN (SELECT key FROM t_meta)",
        "WITH x AS (SELECT * FROM t_meta) SELECT * FROM x",
        "WITH t_meta AS (SELECT * FROM t_meta) SELECT * FROM t_meta",
        "SELECT * FROM query_table('t_meta')",
        "SELECT * FROM query('SELECT * FROM t_meta')",
        "SELECT * FROM duckdb_tables()",
    ] {
        assert!(
            matches!(
                db.query_readonly(bad, QueryLimits::default()),
                Err(StoreError::QueryRefused(_))
            ),
            "{bad}"
        );
    }
    for good in [
        "SELECT path FROM names",
        "WITH x AS (SELECT path FROM names) SELECT count(*) FROM x",
        "SELECT n.path FROM names n JOIN definitions d ON d.id = n.target_id",
        "SELECT * FROM range(3)",
    ] {
        assert!(
            db.query_readonly(good, QueryLimits::default()).is_ok(),
            "{good}"
        );
    }
    let slow = db.query_readonly(
        "SELECT count(*) FROM range(10000000000) a",
        QueryLimits {
            max_steps_k: 50,
            ..Default::default()
        },
    );
    assert!(slow.is_err(), "the time budget interrupts runaway queries");
    assert!(
        s.resolve("sample.add").unwrap().is_some(),
        "the store still works"
    );
}

/// G-BUG-09 (Gemini review of 2026-12-04): a CTE's name admits that name only
/// inside the CTE's own scope, so a CTE in one branch must not let another
/// branch read the catalog table it shadows; and a query ending in a line
/// comment must not comment out the wrapper around it.
#[cfg(feature = "duckdb")]
#[test]
fn duckdb_cte_names_are_scoped_and_comments_end() {
    use sophia_store::query::QueryLimits;
    let dir = tempfile::tempdir().unwrap();
    let s =
        Store::new(sophia_store::duckdb_store::DuckDb::open(dir.path().join("q.duckdb")).unwrap());
    populated(&s);
    let db = s.backend();
    for bad in [
        "SELECT * FROM sqlite_master",
        "SELECT * FROM sqlite_master UNION ALL (WITH sqlite_master AS (SELECT 1, 2, 3, 4, 5) SELECT * FROM sqlite_master)",
        "SELECT sql FROM sqlite_master UNION ALL (WITH sqlite_master AS (SELECT 'x' AS sql) SELECT sql FROM sqlite_master)",
    ] {
        let got = db.query_readonly(bad, QueryLimits::default());
        assert!(
            matches!(got, Err(StoreError::QueryRefused(_))),
            "{bad}: {got:?}"
        );
    }
    let commented = db.query_readonly(
        "SELECT path FROM names -- the paths",
        QueryLimits::default(),
    );
    assert!(commented.is_ok(), "a trailing comment: {commented:?}");
}

/// Issue 32: `;` in a string or a comment is not a second statement.
#[cfg(feature = "duckdb")]
#[test]
fn duckdb_a_semicolon_in_a_string_is_one_statement() {
    use sophia_store::query::QueryLimits;
    let dir = tempfile::tempdir().unwrap();
    let s =
        Store::new(sophia_store::duckdb_store::DuckDb::open(dir.path().join("q.duckdb")).unwrap());
    populated(&s);
    let db = s.backend();
    for good in [
        "SELECT ';' AS c",
        "SELECT path FROM names WHERE path <> 'a;b'",
        "SELECT 1 -- a; b",
        "SELECT 1 /* a; b */",
        "SELECT 1;",
    ] {
        let got = db.query_readonly(good, QueryLimits::default());
        assert!(got.is_ok(), "{good}: {got:?}");
    }
    for bad in [
        "SELECT 1; SELECT 2",
        "SELECT ';'; DELETE FROM t_name",
        "SELECT 1); DELETE FROM t_name; SELECT (1",
        "SELECT 1; COMMIT; DROP TABLE t_name",
    ] {
        let got = db.query_readonly(bad, QueryLimits::default());
        assert!(
            matches!(got, Err(StoreError::QueryRefused(_))),
            "{bad}: {got:?}"
        );
    }
    assert!(!s.read(|tx| tx.names_under("", 1)).unwrap().is_empty());
}

/// B-099: a query that would run for hours stops at its deadline, with the
/// step budget out of the way.
#[cfg(any(feature = "sqlite", feature = "duckdb"))]
fn stops_at_the_deadline<B: Backend + query::ReadOnlyQuery>(store: Store<B>) {
    let records: Vec<Record> = (0..300).map(add_one_more).collect();
    let named: Vec<(String, usize, Visibility)> = (0..300)
        .map(|i| (format!("m.n{i}"), i, Visibility::Public))
        .collect();
    store.add(&records, &named).unwrap();
    let after = std::time::Duration::from_millis(100);
    let limits = query::QueryLimits {
        max_steps_k: u32::MAX,
        deadline: Some(after),
        ..Default::default()
    };
    // 300⁴ = 8.1e9 rows to look at, none of them kept.
    let endless = "SELECT count(a.path) FROM names a, names b, names c, names d \
                   WHERE a.path || b.path || c.path || d.path = ''";
    let got = store.backend().query_readonly(endless, limits);
    assert!(
        matches!(got, Err(StoreError::Deadline { after: a }) if a == after),
        "{got:?}"
    );
    // The connection is usable again.
    let again = store.backend().query_readonly(
        "SELECT count(path) FROM names",
        query::QueryLimits::default(),
    );
    assert!(again.is_ok(), "{again:?}");
}

#[cfg(feature = "sqlite")]
#[test]
fn sqlite_stops_at_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let db = sophia_store::sqlite::Sqlite::open(dir.path().join("s")).unwrap();
    stops_at_the_deadline(Store::new(db));
}

#[cfg(feature = "duckdb")]
#[test]
fn duckdb_stops_at_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let db = sophia_store::duckdb_store::DuckDb::open(dir.path().join("s")).unwrap();
    stops_at_the_deadline(Store::new(db));
}

/// B-133: SQLite reports the read of a view that uses no column (`count(*)`)
/// as a read of the table under it, without the view's name.
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_counts_over_views_without_opening_tables() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::new(sophia_store::sqlite::Sqlite::open(dir.path().join("s")).unwrap());
    populated(&s);
    let db = s.backend();
    for view in query::VIEWS {
        for sql in [
            format!("SELECT count(*) FROM {view}"),
            format!("SELECT count(*) FROM {view} a, {view} b"),
            format!("SELECT EXISTS(SELECT 1 FROM {view})"),
            format!("SELECT count(*) FROM (SELECT * FROM {view})"),
        ] {
            let got = db.query_readonly(&sql, Default::default());
            assert!(got.is_ok(), "{sql}: {got:?}");
        }
    }
    for bad in [
        "SELECT count(*) FROM t_name",
        "SELECT count(*) FROM T_NAME",
        "SELECT count(*) FROM \"t_name\"",
        "SELECT count(*) FROM main.t_definition",
        "SELECT 1 FROM t_meta",
        "SELECT EXISTS(SELECT 1 FROM [t_relation])",
        "SELECT count(*) FROM names, t_name",
        "SELECT count(*) FROM names WHERE EXISTS(SELECT 1 FROM t_meta)",
        "WITH x AS (SELECT 1 FROM t_name) SELECT count(*) FROM x",
        "SELECT path FROM t_name",
        "SELECT count(*) FROM sqlite_master",
        "SELECT count(*) FROM sqlite_schema",
        "SELECT count(*) FROM pragma_table_info('t_name')",
        "PRAGMA table_info(t_name)",
    ] {
        let got = db.query_readonly(bad, Default::default());
        assert!(
            matches!(got, Err(StoreError::QueryRefused(_))),
            "{bad}: {got:?}"
        );
    }
}

/// B-133: over the step budget is its own error, not a refusal.
#[cfg(any(feature = "sqlite", feature = "duckdb"))]
fn reports_the_step_budget<B: Backend + query::ReadOnlyQuery>(store: Store<B>) {
    let records: Vec<Record> = (0..300).map(add_one_more).collect();
    let named: Vec<(String, usize, Visibility)> = (0..300)
        .map(|i| (format!("m.n{i}"), i, Visibility::Public))
        .collect();
    store.add(&records, &named).unwrap();
    let limits = query::QueryLimits {
        max_steps_k: 50,
        ..Default::default()
    };
    let endless = "SELECT count(a.path) FROM names a, names b, names c, names d \
                   WHERE a.path || b.path || c.path || d.path = ''";
    let got = store.backend().query_readonly(endless, limits);
    assert!(
        matches!(got, Err(StoreError::OverBudget { steps_k: 50 })),
        "{got:?}"
    );
}

#[cfg(feature = "sqlite")]
#[test]
fn sqlite_reports_the_step_budget() {
    let dir = tempfile::tempdir().unwrap();
    let db = sophia_store::sqlite::Sqlite::open(dir.path().join("s")).unwrap();
    reports_the_step_budget(Store::new(db));
}

#[cfg(feature = "duckdb")]
#[test]
fn duckdb_reports_the_step_budget() {
    let dir = tempfile::tempdir().unwrap();
    let db = sophia_store::duckdb_store::DuckDb::open(dir.path().join("s")).unwrap();
    reports_the_step_budget(Store::new(db));
}
