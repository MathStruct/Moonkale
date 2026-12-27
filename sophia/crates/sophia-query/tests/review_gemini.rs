//! Probes for the Gemini 4 Carbon review (2026-12-04) of `sophia-query`,
//! kept as regression tests: G-BUG-18 (SQL `GROUP BY` over constants),
//! G-BUG-19 (annotation and fact scans of subjects that are neither a
//! definition nor a nominal entity) and G-BUG-20 (checking before
//! canonicalising). See `vault/Research/Review 2026-12-04 Gemini Carbon
//! (external).md`.

use std::collections::HashSet;

use sophia_hash::{Digest, Record, Status};
use sophia_query::{Error, Limits, Prepared, Strategy, Val, prepare, prepare_text};
use sophia_store::{Annotation, Fact, Store, Visibility};

fn id(i: u64) -> Digest {
    Digest::of(&i.to_le_bytes())
}

fn fake(i: u64, kind: &str) -> Record {
    Record {
        id: id(i),
        lang: "test".into(),
        normaliser: "test@0".into(),
        kind: kind.into(),
        component: id(i),
        index: 0,
        component_size: 1,
        bytes: i.to_le_bytes().to_vec(),
        display: Vec::new(),
        status: Status::Complete,
        refs: Vec::new(),
        nominal_refs: Vec::new(),
    }
}

fn store(dir: &std::path::Path) -> Store<sophia_store::sqlite::Sqlite> {
    let s = Store::new(sophia_store::sqlite::Sqlite::open(dir.join("q.sqlite")).unwrap());
    let records: Vec<Record> = (0..6)
        .map(|i| fake(i, ["method", "data"][i as usize % 2]))
        .collect();
    s.add(&records, &[("g.a".into(), 0, Visibility::Public)])
        .unwrap();
    s
}

fn native(
    s: &Store<sophia_store::sqlite::Sqlite>,
    p: &Prepared,
    params: &[Val],
) -> HashSet<Vec<Val>> {
    s.read(|tx| {
        Ok(p.run(tx, params, Limits::default(), Strategy::Auto)
            .unwrap())
    })
    .unwrap()
    .rows
    .into_iter()
    .collect()
}

/// Both executors give the same rows, for both programs.
fn agree(s: &Store<sophia_store::sqlite::Sqlite>, text: &str, params: &[Val]) -> HashSet<Vec<Val>> {
    let p = prepare_text(text).unwrap();
    let want = native(s, &p, params);
    for strategy in [Strategy::Plain, Strategy::Auto] {
        let got: HashSet<Vec<Val>> =
            sophia_query::run_sql(s.backend(), &p, params, Limits::default(), strategy)
                .unwrap_or_else(|e| panic!("{e}\n{:?}", p.to_sql(params, strategy)))
                .rows
                .into_iter()
                .collect();
        assert_eq!(
            got,
            want,
            "{strategy:?}\n{}",
            p.to_sql(params, strategy).unwrap()
        );
    }
    want
}

/// G-BUG-18: an output bound to an integer constant or parameter is grouped
/// by that value, not read as a `GROUP BY` column ordinal.
#[test]
fn grouping_by_a_constant_is_not_an_ordinal() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    for n in [1, 2, 5] {
        let rows = agree(
            &s,
            &format!("query q()\n select n, count(d) where def(d, _) && n == {n}\nend"),
            &[],
        );
        assert_eq!(rows, HashSet::from([vec![Val::Int(n), Val::Int(6)]]));
        let rows = agree(
            &s,
            "query q(m::Int)\n select n, count(d) where def(d, _) && n == m\nend",
            &[Val::Int(n)],
        );
        assert_eq!(rows, HashSet::from([vec![Val::Int(n), Val::Int(6)]]));
    }
    agree(
        &s,
        "query q()\n select k, n, count(d) where def(d, k) && n == 2\nend",
        &[],
    );
    // No input rows: no group, but a bare count is one row of 0.
    let rows = agree(
        &s,
        "query q()\n select n, count(d) where def(d, \"none\") && n == 2\nend",
        &[],
    );
    assert!(rows.is_empty(), "{rows:?}");
    let rows = agree(
        &s,
        "query q()\n select count(d) where def(d, \"none\")\nend",
        &[],
    );
    assert_eq!(rows, HashSet::from([vec![Val::Int(0)]]));
}

/// G-BUG-18: a text constant with an interior NUL byte.
#[test]
fn text_constants_may_hold_nul() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    agree(
        &s,
        "query q(p::Text)\n select d where name(p, d)\nend",
        &[Val::Text("g.\0a".into())],
    );
    let rows = agree(
        &s,
        "query q(p::Text)\n select x where name(x, _) && startswith(x, p)\nend",
        &[Val::Text("g.\0".into())],
    );
    assert!(rows.is_empty(), "{rows:?}");
    let rows = agree(
        &s,
        "query q(p::Text)\n select x where name(x, _) && startswith(x, p)\nend",
        &[Val::Text("g.".into())],
    );
    assert_eq!(rows.len(), 1);
}

/// G-BUG-19: annotations and facts on a subject that is no definition or
/// nominal entity (here an annotation, and an external digest) are found
/// by a full scan in both executors.
#[test]
fn scans_find_every_subject() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let on_def = Annotation::new("note", vec![id(1)], Vec::new(), None);
    let on_note = Annotation::new("note", vec![on_def.id], Vec::new(), None);
    let external = Annotation::new("note", vec![id(99)], Vec::new(), None);
    for a in [&on_def, &on_note, &external] {
        s.annotate(a).unwrap();
    }
    let f = Fact::new("typed", id(98), b"T".to_vec(), ("t", "1"), Vec::new(), 0);
    s.record_fact(&f).unwrap();
    let rows = agree(
        &s,
        "query q()\n select a, x where annotation(a, \"note\", x)\nend",
        &[],
    );
    assert_eq!(rows.len(), 3, "{rows:?}");
    let rows = agree(&s, "query q()\n select f, x where fact(f, k, x)\nend", &[]);
    assert_eq!(rows, HashSet::from([vec![Val::Id(f.id), Val::Id(id(98))]]));
}

/// G-BUG-20: malformed IR is refused with an error, not a panic.
#[test]
fn malformed_ir_is_refused() {
    let p = prepare_text("query q()\n r(a) = def(a, _)\n select a where r(a)\nend").unwrap();
    let mut q = p.query.clone();
    q.rules[0].head = 7;
    assert!(matches!(prepare(&q, &p.names), Err(Error::Check(_))));
    let mut q = p.query.clone();
    q.select.body[0] = sophia_query::ir::Literal::Pos(sophia_query::ir::Atom {
        pred: sophia_query::ir::Pred::Local(9),
        args: vec![sophia_query::ir::Term::Var(0)],
    });
    assert!(matches!(prepare(&q, &p.names), Err(Error::Check(_))));
}

/// G-BUG-20: a rule the select never reaches is still checked.
#[test]
fn unreachable_rules_are_checked() {
    for text in [
        // unstratified
        "query q()\n dead(x) = def(x, _) && !dead(x)\n select a where def(a, _)\nend",
        // unsafe: `y` occurs only in the head
        "query q()\n bad(x, y) = def(x, _)\n select a where def(a, _)\nend",
    ] {
        assert!(prepare_text(text).is_err(), "{text}");
    }
}

/// G-BUG-19 on the other backends: the native scan finds every subject.
fn scans_find_every_subject_on<B: sophia_store::Backend>(s: Store<B>) {
    s.add(&[fake(1, "data")], &[]).unwrap();
    let on_def = Annotation::new("note", vec![id(1)], Vec::new(), None);
    let on_note = Annotation::new("note", vec![on_def.id], Vec::new(), None);
    let external = Annotation::new("note", vec![id(99), id(1)], Vec::new(), None);
    for a in [&on_def, &on_note, &external] {
        s.annotate(a).unwrap();
    }
    let f = Fact::new("typed", id(98), b"T".to_vec(), ("t", "1"), Vec::new(), 0);
    s.record_fact(&f).unwrap();
    let scan = |text: &str| -> HashSet<Vec<Val>> {
        let p = prepare_text(text).unwrap();
        s.read(|tx| Ok(p.run(tx, &[], Limits::default(), Strategy::Auto).unwrap()))
            .unwrap()
            .rows
            .into_iter()
            .collect()
    };
    let want: HashSet<Vec<Val>> = [
        (on_def.id, id(1)),
        (on_note.id, on_def.id),
        (external.id, id(99)),
        (external.id, id(1)),
    ]
    .into_iter()
    .map(|(a, x)| vec![Val::Id(a), Val::Id(x)])
    .collect();
    assert_eq!(
        scan("query q()\n select a, x where annotation(a, \"note\", x)\nend"),
        want
    );
    assert_eq!(
        scan("query q()\n select f, x where fact(f, k, x)\nend"),
        HashSet::from([vec![Val::Id(f.id), Val::Id(id(98))]])
    );
}

#[test]
fn scans_find_every_subject_redb() {
    let dir = tempfile::tempdir().unwrap();
    scans_find_every_subject_on(Store::new(
        sophia_store::redb_store::Redb::open(dir.path().join("s.redb")).unwrap(),
    ));
}

#[cfg(feature = "duckdb")]
#[test]
fn scans_find_every_subject_duckdb() {
    let dir = tempfile::tempdir().unwrap();
    scans_find_every_subject_on(Store::new(
        sophia_store::duckdb_store::DuckDb::open(dir.path().join("s.duckdb")).unwrap(),
    ));
}

/// Codex's review of the G-BUG-18 fix: the empty prefix, which a byte
/// comparison in SQLite once missed (`substr(X'', 1, 0)` is NULL).
#[test]
fn the_empty_prefix_matches() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let rows = agree(
        &s,
        "query q()\n select x where x == \"\" && startswith(x, \"\")\nend",
        &[],
    );
    assert_eq!(rows, HashSet::from([vec![Val::Text(String::new())]]));
    let rows = agree(
        &s,
        "query q()\n select x where name(x, _) && startswith(x, \"\")\nend",
        &[],
    );
    assert_eq!(rows.len(), 1);
}

/// Codex's review of the G-BUG-20 fix: an output variable out of range.
#[test]
fn an_output_out_of_range_is_refused() {
    let p = prepare_text("query q()\n select d where def(d, _)\nend").unwrap();
    let mut q = p.query.clone();
    q.select.outputs[0] = sophia_query::ir::Output::Var(q.select.vars);
    assert!(matches!(prepare(&q, &p.names), Err(Error::Check(_))));
}

/// Codex's review: a local predicate without arguments, which the syntax
/// refuses, is refused in IR too (SQL has no translation of it).
#[test]
fn nullary_predicates_are_refused() {
    let p = prepare_text(
        "query q()\n ready(x) = def(x, \"data\")\n select n where ready(_) && n == 5\nend",
    )
    .unwrap();
    let mut q = p.query.clone();
    q.preds[0] = 0;
    q.rules[0].args.clear();
    for l in &mut q.select.body {
        if let sophia_query::ir::Literal::Pos(a) = l
            && a.pred == sophia_query::ir::Pred::Local(0)
        {
            a.args.clear();
        }
    }
    assert!(matches!(prepare(&q, &p.names), Err(Error::Check(_))));
}

/// G-BUG-19 (B-099): SQL honours the deadline, as the native executor does.
#[test]
fn sql_honours_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let p = prepare_text("query q()\n select d where def(d, _)\nend").unwrap();
    let limits = Limits {
        deadline: Some(std::time::Duration::ZERO),
        ..Limits::default()
    };
    for strategy in [Strategy::Plain, Strategy::Auto] {
        let got = sophia_query::run_sql(s.backend(), &p, &[], limits, strategy);
        assert!(
            matches!(got, Err(sophia_query::Error::Limit(ref m)) if m.contains("deadline")),
            "{got:?}"
        );
    }
}

/// B-133: over the step budget, SQL says `Limit` as the native executor does.
#[test]
fn sql_over_the_step_budget_is_a_limit() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let p = prepare_text(
        "query q()\n select a, b, c, d, e where def(a, _) && def(b, _) && def(c, _) \
         && def(d, _) && def(e, _)\nend",
    )
    .unwrap();
    let limits = Limits {
        max_steps_k: 1,
        ..Limits::default()
    };
    let native = s
        .read(|tx| Ok(p.run(tx, &[], limits, Strategy::Plain)))
        .unwrap();
    assert!(matches!(native, Err(Error::Limit(_))), "{native:?}");
    let got = sophia_query::run_sql(s.backend(), &p, &[], limits, Strategy::Plain);
    assert!(matches!(got, Err(Error::Limit(_))), "{got:?}");
}
