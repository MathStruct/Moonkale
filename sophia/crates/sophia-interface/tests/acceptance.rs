//! SPEC-004 §9 on Sophia's side: the operations Moonkale's adapter will call,
//! exercised directly, on both backends.

use sophia_hash::Digest;
use sophia_interface::*;
use sophia_store::Backend;

fn sample<B: Backend + Sync>(b: B) -> Interface<B> {
    let i = Interface::open(b, "daniel").unwrap();
    i.load_sample().unwrap();
    i
}

fn names(g: &Subgraph) -> Vec<String> {
    let mut v: Vec<String> = g
        .nodes
        .iter()
        .map(|n| format!("{}:{}", n.kind, n.label))
        .collect();
    v.sort();
    v
}

fn browsing<B: Backend + Sync>(i: Interface<B>) {
    // 1. Namespaces, names and definitions draw.
    let root = i.children(&i.root()).unwrap();
    assert_eq!(
        names(&root),
        vec!["Directory:sample", "sophia:Settings:rendering profile"]
    );
    let sample = i.children(&Key::ns("sample")).unwrap();
    assert!(names(&sample).contains(&"Name:add".to_string()));
    assert!(names(&sample).contains(&"Name:parent".to_string()));
    assert_eq!(
        sample.nodes.len(),
        18,
        "16 definitions' names and 2 relations"
    );

    let add = i.node(&Key::name("sample.add")).unwrap().unwrap();
    assert_eq!(add.kind, "Name");
    let g = i
        .neighbours(&Key::name("sample.add"), 2, Direction::Both, 100)
        .unwrap();
    let def = g
        .nodes
        .iter()
        .find(|n| n.kind == "Definition" && n.label == "add")
        .expect("definition");
    assert!(
        def.props
            .contains(&("def_kind".into(), Prop::Text("function".into())))
    );
    assert!(g.edges.iter().any(|e| e.kind == "Names"));
    assert!(
        g.edges.iter().any(|e| e.kind == "References"),
        "add references Nat"
    );

    // A relation is nominal; its signature and rules are its members.
    let rel = i
        .neighbours(&Key::name("sample.ancestor"), 2, Direction::Both, 100)
        .unwrap();
    assert_eq!(rel.edges.iter().filter(|e| e.kind == "MethodOf").count(), 3);
}

fn editing<B: Backend + Sync>(i: Interface<B>) {
    let key = Key::name("sample.double");
    let (text, v0) = i.fetch_text(&key).unwrap();
    assert_eq!(text, "function double(x::Int64)::Int64\n    x + x\nend\n");
    let before = i.store().resolve("sample.double").unwrap().unwrap().target;

    // 2. Edit as text: the name moves to new content.
    let w = i
        .write_text(
            &key,
            v0,
            "function double(x::Int64)::Int64\n    2 * x\nend\n",
        )
        .unwrap();
    assert_ne!(w.version, v0, "the token changes when the name moves");
    let after = i.store().resolve("sample.double").unwrap().unwrap().target;
    assert_ne!(before, after);
    assert_eq!(
        i.fetch_text(&key).unwrap().0,
        "function double(x::Int64)::Int64\n    2 * x\nend\n"
    );

    // Saving the unchanged text writes nothing and keeps the version.
    let seq = i.store().last_seq().unwrap();
    let (t, v1) = i.fetch_text(&key).unwrap();
    assert_eq!(i.write_text(&key, v1, &t).unwrap().version, v1);
    assert_eq!(i.store().last_seq().unwrap(), seq);

    // 3. A parse error is a diagnostic with a range, and nothing changes.
    match i.write_text(&key, v1, "function double(x::Int64)::Int64\n    2 *\nend\n") {
        Err(EditError::Diagnostics(d)) => assert!(d[0].span.start > 0),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        i.store().resolve("sample.double").unwrap().unwrap().target,
        after
    );

    // A stale version is a conflict.
    assert!(matches!(
        i.write_text(&key, v0, "function double(x::Int64)::Int64\n    x\nend\n"),
        Err(EditError::Conflict { .. })
    ));

    // Editing one member of a recursive group re-hashes the whole group.
    let (even_text, ve) = i.fetch_text(&Key::name("sample.even")).unwrap();
    assert!(even_text.contains("function odd"), "{even_text}");
    let edited = even_text.replace(
        "zero => true",
        "zero => !true".replace("!true", "true == true").as_str(),
    );
    i.write_text(&Key::name("sample.even"), ve, &edited)
        .unwrap();
    let e = i
        .store()
        .resolve("sample.even")
        .unwrap()
        .unwrap()
        .target
        .digest();
    let o = i
        .store()
        .resolve("sample.odd")
        .unwrap()
        .unwrap()
        .target
        .digest();
    let (re, ro) = (
        i.store().record(&e).unwrap().unwrap(),
        i.store().record(&o).unwrap().unwrap(),
    );
    assert_eq!(re.component, ro.component, "still one recursive group");
}

fn renaming_and_feed<B: Backend + Sync>(i: Interface<B>) {
    let start = i.store().last_seq().unwrap();
    // 4. A rename (Moonkale passes `/` paths) shows up in the change feed.
    let k = i
        .rename(&Key::name("sample.double"), "sample/twice")
        .unwrap();
    assert_eq!(k, Key::name("sample.twice"));
    let (changes, next, more) = i.changes_since(start, 100).unwrap();
    assert!(!more && next > start);
    assert!(
        changes
            .iter()
            .any(|c| c.keys.contains(&Key::name("sample.twice")))
    );
    assert!(
        changes
            .iter()
            .any(|c| c.keys.contains(&Key::name("sample.double")))
    );
}

fn profiles_switch<B: Backend + Sync>(i: Interface<B>) {
    // 5. Switching the reader's profile reprints; no id changes.
    let id = i.store().resolve("sample.add").unwrap().unwrap().target;
    let (s, v) = i.fetch_text(&Key::settings()).unwrap();
    assert!(s.contains("based_on = \"julia\""), "{s}");
    let start = i.store().last_seq().unwrap();
    i.write_text(&Key::settings(), v, "based_on = rust\n")
        .unwrap();
    let (rust, _) = i.fetch_text(&Key::name("sample.add")).unwrap();
    assert!(
        rust.starts_with("fn add(a: Nat, b: Nat) -> Nat {"),
        "{rust}"
    );
    assert_eq!(i.store().resolve("sample.add").unwrap().unwrap().target, id);
    let (changes, _, _) = i.changes_since(start, 100).unwrap();
    assert!(changes.iter().any(|c| c.reprint_all));

    // Editing in the Rust profile works too.
    let (t, ver) = i.fetch_text(&Key::name("sample.add")).unwrap();
    i.write_text(&Key::name("sample.add"), ver, &t).unwrap();
    assert_eq!(
        i.store().resolve("sample.add").unwrap().unwrap().target,
        id,
        "a round trip changes nothing"
    );

    // Another reader still sees Julia.
    let other = Interface::open_existing_for_test(&i, "someone");
    assert!(other.starts_with("function add"));

    // A bad settings text is a diagnostic.
    let (_, v2) = i.fetch_text(&Key::settings()).unwrap();
    assert!(matches!(
        i.write_text(&Key::settings(), v2, "this is not a setting"),
        Err(EditError::Diagnostics(_))
    ));
}

fn creating<B: Backend + Sync>(i: Interface<B>) {
    // New definitions, a new relation and a rule in one text.
    let text = "function triple(x::Int64)::Int64\n    3 * x\nend\n\nrelation likes :: Nat --> Nat --> Prop\n\nrule likes_self(X) = likes(X, X)\n\nconst unknown::Int64 = math.sqrt(2)\n";
    let (key, w) = i.create_text(&Key::ns("sample"), "triple", text).unwrap();
    assert_eq!(key, Key::name("sample.triple"));
    assert_eq!(w.warnings.len(), 1, "math.sqrt is unresolved");
    let likes = i.store().resolve("sample.likes").unwrap().unwrap().target;
    let members = i.store().methods(&likes.digest()).unwrap();
    assert_eq!(members.len(), 2, "signature and rule");
    assert!(matches!(
        i.create_text(&Key::ns("sample"), "x", "const triple::Int64 = 1\n"),
        Err(EditError::Refused(_))
    ));
    let d = i.create_dir(&Key::ns("sample"), "empty").unwrap();
    assert!(
        i.children(&Key::ns("sample"))
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.key == d)
    );
    // Definitions are immutable.
    assert!(matches!(
        i.write_text(&Key::Content(likes.digest()), 0, ""),
        Err(EditError::Refused(_))
    ));
}

#[test]
fn sql_returns_a_table_and_a_subgraph() {
    let dir = tempfile::tempdir().unwrap();
    let i = sample(sophia_store::sqlite::Sqlite::open(dir.path().join("s.sqlite")).unwrap());
    let (t, g) = i
        .sql(
            "SELECT id, kind FROM definitions WHERE kind = 'method'",
            Default::default(),
        )
        .unwrap();
    assert_eq!(t.rows.len(), 7);
    assert_eq!(g.nodes.len(), 7);
    assert!(i.sql("DELETE FROM t_name", Default::default()).is_err());
    assert_eq!(
        Interface::<sophia_store::sqlite::Sqlite>::classify("sql"),
        Risk::ReadOnly
    );
    assert_eq!(
        Interface::<sophia_store::sqlite::Sqlite>::classify("cypher"),
        Risk::Unsupported
    );
}

/// The target of a name.
fn target<B: Backend + Sync>(i: &Interface<B>, path: &str) -> Key {
    Key::Content(i.store().resolve(path).unwrap().unwrap().target.digest())
}

fn edge(from: &Key, to: &Key, kind: &str) -> EdgeView {
    EdgeView {
        from: from.clone(),
        to: to.clone(),
        kind: kind.into(),
        props: vec![],
    }
}

fn around<B: Backend + Sync>(i: &Interface<B>, key: &Key, dir: Direction) -> Vec<EdgeView> {
    i.neighbours(key, 1, dir, 1000).unwrap().edges
}

/// B-103 (issue #54): `Annotates` is seen from the subject's side too, when
/// the subject is an annotation or a nominal entity.
fn annotation_edges_from_every_subject<B: Backend + Sync>(i: Interface<B>) {
    let Key::Content(add) = target(&i, "sample.add") else {
        unreachable!()
    };
    let Key::Content(rel) = target(&i, "sample.ancestor") else {
        unreachable!()
    };
    let note = |subject, text: &str| {
        let a = sophia_store::Annotation::new("doc", vec![subject], text.into(), None);
        i.store().annotate(&a).unwrap();
        a.id
    };
    let first = note(add, "on a definition");
    for (subject, a) in [
        (add, first),
        (first, note(first, "on an annotation")),
        (rel, note(rel, "on a nominal entity")),
    ] {
        let e = edge(&Key::Content(a), &Key::Content(subject), "Annotates");
        let got = around(&i, &Key::Content(subject), Direction::In);
        assert!(got.contains(&e), "{e:?} not in {got:?}");
    }
}

/// B-105 (issue #35): the edges seen from either end.
fn edges_from_both_ends<B: Backend + Sync>(i: Interface<B>) {
    let has = |at: &Key, dir, from: &Key, to: &Key, kind: &str| {
        let got = around(&i, at, dir);
        assert!(
            got.contains(&edge(from, to, kind)),
            "{kind} {from:?} -> {to:?} not in {got:?}"
        );
    };
    let (add, test) = (target(&i, "sample.add"), target(&i, "sample.add_test"));
    let (rule, rel) = (
        target(&i, "sample.ancestor_base"),
        target(&i, "sample.ancestor"),
    );
    let plus = Key::Content(sophialang_core::samples::builtin("+"));
    let double = target(&i, "sample.double");

    // A method's `MethodOf`, from the method.
    has(&rule, Direction::Out, &rule, &rel, "MethodOf");
    // Calls and references of nominal entities, from both ends.
    has(&double, Direction::Out, &double, &plus, "References");
    has(&double, Direction::Out, &double, &plus, "Calls");
    has(&plus, Direction::In, &double, &plus, "References");
    has(&plus, Direction::In, &double, &plus, "Calls");
    has(&rule, Direction::Out, &rule, &rel, "Calls");
    has(&rel, Direction::In, &rule, &rel, "Calls");
    // Calls and tests of a definition, from the definition.
    has(&add, Direction::In, &test, &add, "Calls");
    has(&add, Direction::In, &test, &add, "Tests");

    // Supersedes and the lineage, after an edit.
    let key = Key::name("sample.double");
    let (_, v) = i.fetch_text(&key).unwrap();
    i.write_text(
        &key,
        v,
        "function double(x::Int64)::Int64\n    2 * x\nend\n",
    )
    .unwrap();
    let new = target(&i, "sample.double");
    has(&new, Direction::Out, &new, &double, "sophia:Supersedes");
    has(&double, Direction::In, &new, &double, "sophia:Supersedes");

    let all = i.all(10_000).unwrap();
    let lineage = all
        .nodes
        .iter()
        .find(|n| n.kind == "sophia:Lineage")
        .expect("the edited definition's lineage is in all()");
    for d in [&double, &new] {
        let e = edge(d, &lineage.key, "sophia:InLineage");
        assert!(all.edges.contains(&e), "{e:?}");
    }
    assert!(
        all.edges
            .contains(&edge(&new, &double, "sophia:Supersedes"))
    );
}

/// B-105 (issue #37): a text cannot change what kind of thing a name is.
fn a_name_keeps_its_kind<B: Backend + Sync>(i: Interface<B>) {
    let generic = i
        .store()
        .new_nominal(sophialang_core::LANG, "abstract", "sample.g")
        .unwrap();
    assert!(
        i.store().resolve("sample.g").unwrap().is_some(),
        "{generic:?}"
    );
    let seq = i.store().last_seq().unwrap();
    let relation = |name: &str| format!("relation {name}::Nat --> Prop\n");
    let function = |name: &str| format!("function {name}(x::Int64)::Int64\n    x\nend\n");
    let ns = Key::ns("sample");
    for (name, text) in [
        ("g", relation("g")),
        ("g", function("g")),
        ("ancestor", relation("ancestor")),
        ("ancestor", function("ancestor")),
        ("double", relation("double")),
    ] {
        let r = i.create_text(&ns, name, &text);
        assert!(r.is_err(), "create_text of {text:?}: {r:?}");
        assert_eq!(i.store().last_seq().unwrap(), seq, "{text:?} wrote");
    }
    for (path, text) in [
        ("sample.g", relation("g")),
        ("sample.g", function("g")),
        ("sample.ancestor", function("ancestor")),
        ("sample.double", relation("double")),
    ] {
        let key = Key::name(path);
        let token = i.text_token(path).unwrap();
        let r = i.write_text(&key, token, &text);
        assert!(r.is_err(), "write_text of {text:?}: {r:?}");
        assert_eq!(i.store().last_seq().unwrap(), seq, "{text:?} wrote");
    }
}

/// B-105 (issue #37): a rule whose head changes leaves its old relation.
fn a_rule_leaves_its_old_relation<B: Backend + Sync>(i: Interface<B>) {
    let key = Key::name("sample.ancestor_base");
    let Key::Content(ancestor) = target(&i, "sample.ancestor") else {
        unreachable!()
    };
    let Key::Content(parent) = target(&i, "sample.parent") else {
        unreachable!()
    };
    let Key::Content(old) = target(&i, "sample.ancestor_base") else {
        unreachable!()
    };
    let (text, token) = i.fetch_text(&key).unwrap();
    let moved = text.replace(
        "ancestor(X, Y) :- parent(X, Y)",
        "parent(X, Y) :- ancestor(X, Y)",
    );
    assert_ne!(moved, text);
    let (file, export_token) = {
        let e = i.export("sample").unwrap();
        (e.text.replace(text.trim_end(), moved.trim_end()), e.token)
    };
    let p = i.propose_text("sample", &file, export_token).unwrap();
    let removed = &p.proposal.files[0].members_removed;
    assert!(
        removed.contains(&("sample.ancestor".to_string(), old)),
        "{removed:?}"
    );

    i.write_text(&key, token, &moved).unwrap();
    assert!(!i.store().methods(&ancestor).unwrap().contains(&old));
    let Key::Content(new) = target(&i, "sample.ancestor_base") else {
        unreachable!()
    };
    assert!(i.store().methods(&parent).unwrap().contains(&new));
    assert!(!i.store().methods(&ancestor).unwrap().contains(&new));

    // A rule that becomes a function leaves its relation too.
    let token = i.text_token("sample.ancestor_base").unwrap();
    i.write_text(
        &key,
        token,
        "function ancestor_base(x::Int64)::Int64\n    x\nend\n",
    )
    .unwrap();
    assert!(!i.store().methods(&parent).unwrap().contains(&new));
}

/// B-105 (issue #37): `create_text` returns the token of what it made.
fn a_created_definition_has_its_token<B: Backend + Sync>(i: Interface<B>) {
    let (key, w) = i
        .create_text(
            &Key::ns("sample"),
            "thrice",
            "function thrice(x::Int64)::Int64\n    x + x + x\nend\n",
        )
        .unwrap();
    assert_ne!(w.version, 0);
    assert_eq!(w.version, i.fetch_text(&key).unwrap().1);
}

/// B-105 (issue #37): an unedited export proposes no change, with a nominal
/// entity that has no text and a recursive group that leaves the namespace.
fn an_export_always_proposes_back<B: Backend + Sync>(i: Interface<B>) {
    i.store()
        .new_nominal(sophialang_core::LANG, "abstract", "sample.g")
        .unwrap();
    let unchanged = |what: &str| {
        let e = i.export("sample").unwrap();
        let p = i.propose_text("sample", &e.text, e.token).unwrap();
        assert!(p.changes_nothing(), "{what}: {p:?}\n{}", e.text);
    };
    unchanged("the name of an entity without text");
    i.store().rename("sample.odd", "other.odd", None).unwrap();
    unchanged("half of a group in another namespace");
    i.store().remove("other.odd", None).unwrap();
    unchanged("half of a group without a name");
}

/// B-110: what an export does not define is listed with the reason, and
/// saving the export back leaves it alone.
fn an_export_lists_what_it_leaves_out<B: Backend + Sync>(i: Interface<B>) {
    let complete = i.export("sample").unwrap();
    assert_eq!(complete.left_out, [], "the sample prints whole");

    let store = i.store();
    let nominal = store
        .new_nominal(sophialang_core::LANG, "abstract", "sample.g")
        .unwrap();
    assert!(store.nominal(&nominal).unwrap().is_some());
    // The store takes this name, but a text reads it as `plus`.
    store.rename("sample.add", "sample.`plus`", None).unwrap();
    store.rename("sample.odd", "other.odd", None).unwrap();

    let e = i.export("sample").unwrap();
    let why = |name: &str| {
        let found: Vec<_> = e.left_out.iter().filter(|(n, _)| n == name).collect();
        assert_eq!(found.len(), 1, "{name}: {:?}", e.left_out);
        found[0].1.clone()
    };
    assert_eq!(why("sample.g"), LeftOut::NoText);
    assert_eq!(why("sample.even"), LeftOut::SplitGroup);
    let LeftOut::NotReadBack(reason) = why("sample.`plus`") else {
        panic!("{:?}", e.left_out);
    };
    assert_eq!(e.left_out.len(), 3, "{:?}", e.left_out);
    assert!(e.text.contains(&reason), "{reason}: {}", e.text);
    for (n, _) in &e.left_out {
        assert!(!e.spans.iter().any(|(s, _, _)| s == n), "{n} has a span");
    }

    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}\n{}", e.text);

    // A text cannot define a name the export left out.
    let more = format!("{}\nconst even::Int64 = 1\n", e.text);
    let p = i.propose_text("sample", &more, e.token).unwrap();
    assert!(p.proposal.error.is_some(), "{p:?}");

    // The editor's text of that name defines nothing, and saving it is
    // refused instead of removing the name.
    let key = Key::name("sample.`plus`");
    let (text, token) = i.fetch_text(&key).unwrap();
    assert!(text.lines().all(|l| l.starts_with('#')), "{text}");
    assert!(i.write_text(&key, token, &text).is_err());
    assert!(store.resolve("sample.`plus`").unwrap().is_some());
}

/// Issue #37 (G-BUG-17): two readers never share a personal profile, and
/// settings that could do nothing are refused.
#[test]
fn settings_are_checked() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("s");
    let open = |reader: &str| {
        Interface::open(sophia_store::sqlite::Sqlite::open(&db).unwrap(), reader).unwrap()
    };
    let key = Key::settings();
    let i = open("daniel");
    let (_, v) = i.fetch_text(&key).unwrap();
    for text in ["bloks = braces\n", "based_on = reader-daniel\n"] {
        let r = i.write_text(&key, v, text);
        assert!(
            matches!(r, Err(EditError::Diagnostics(_))),
            "{text:?}: {r:?}"
        );
    }
    // Saving unchanged settings keeps working, also after an empty save.
    let w = i.write_text(&key, v, "").unwrap();
    let (text, _) = i.fetch_text(&key).unwrap();
    i.write_text(&key, w.version, &text).unwrap();
    let mut titles = std::collections::HashSet::new();
    for reader in ["a/b", "a.b", "a_b"] {
        let (text, _) = open(reader).fetch_text(&key).unwrap();
        let title = text.lines().next().unwrap().to_string();
        assert!(titles.insert(title), "{reader}: {text}");
    }
}

/// Left over from issue #40: a newline or a tab may follow `query`.
#[test]
fn a_query_keyword_may_end_a_line() {
    let d = tempfile::tempdir().unwrap();
    let i = sample(sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap());
    let ns = Key::ns("sample");
    for (name, gap) in [("q1", "\n"), ("q2", "\t")] {
        let text = format!("query{gap}{name}\n    select p where name(p, _)\nend");
        let (key, _) = i.create_text(&ns, name, &text).unwrap();
        let (printed, v) = i.fetch_text(&key).unwrap();
        assert!(printed.starts_with("query"), "{printed}");
        i.write_text(&key, v, &text).unwrap();
    }
}

/// Issue #37 (G-BUG-17): a parse error in a query with letters of more than
/// one byte is a diagnostic, wherever the text is cut.
#[test]
fn a_broken_query_is_a_diagnostic() {
    let d = tempfile::tempdir().unwrap();
    let i = sample(sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap());
    let text = "query q(x) = def(x, \"é∀🙂\"), x != ∀é 🙂";
    for (n, _) in text.char_indices().skip(7) {
        for cut in [text[..n].to_string(), format!("{}é∀", &text[..n])] {
            let _ = i.create_text(&Key::ns("sample"), "q", &cut);
        }
    }
}

/// SPEC-010 §8, acceptance 1 to 3: an accept leaves what the proposal
/// listed, in one transaction.
fn an_accept_applies_the_proposal<B: Backend + Sync>(i: Interface<B>) {
    let resolve = |p: &str| i.store().resolve(p).unwrap().map(|n| n.target.digest());
    let old_double = resolve("sample.double").unwrap();
    let norm = resolve("sample.norm").unwrap();
    let base = resolve("sample.ancestor_base").unwrap();
    let ancestor = resolve("sample.ancestor").unwrap();
    let e = i.export("sample").unwrap();
    let span = |name: &str| {
        let (_, a, b) = e.spans.iter().find(|s| s.0 == name).unwrap().clone();
        e.text[a as usize..b as usize].to_string()
    };
    // Edit `double`, rename `norm`, drop a rule, add a function and a
    // relation with a rule.
    let text = e
        .text
        .replace("x + x", "2 * x")
        .replace("function norm(", "function length(")
        .replace(&span("sample.ancestor_base"), "")
        + "\nrelation twin::Nat --> Nat --> Prop\n\nrule twins(X, Y) = twin(X, Y) :- parent(X, Y)\n";

    let p = i.propose_text("sample", &text, e.token).unwrap();
    assert!(p.proposal.error.is_none(), "{p:?}");
    let file = &p.proposal.files[0];
    let names = |l: &[(String, Digest)]| l.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(
        p.renames,
        [("sample.norm".to_string(), "sample.length".to_string())]
    );
    assert_eq!(names(&file.names_removed), ["sample.ancestor_base"]);
    assert_eq!(names(&file.names_added), ["sample.twins", "sample.twin"]);
    assert_eq!(file.names_retargeted[0].0, "sample.double");
    assert!(
        file.members_removed
            .contains(&("sample.ancestor".into(), base)),
        "{file:?}"
    );

    // A stale token and a refusal write nothing.
    let seq = i.store().last_seq().unwrap();
    let stale = i.accept_text("sample", &text, e.token ^ 1);
    assert!(
        matches!(stale, Err(EditError::Conflict { .. })),
        "{stale:?}"
    );
    for bad in [
        format!("{text}\nfunction broken(\n"),
        format!("{text}\nrelation double::Nat --> Prop\n"),
    ] {
        assert!(i.accept_text("sample", &bad, e.token).is_err(), "{bad}");
    }
    assert_eq!(i.store().last_seq().unwrap(), seq);

    let w = i.accept_text("sample", &text, e.token).unwrap();
    for (name, _, new) in &file.names_retargeted {
        assert_eq!(resolve(name), Some(*new), "{name}");
    }
    for (name, id) in &file.names_added {
        // A new relation's id is drawn anew by the accept.
        if name != "sample.twin" && name != "sample.twins" {
            assert_eq!(resolve(name), Some(*id), "{name}");
        }
        assert!(resolve(name).is_some(), "{name}");
    }
    assert_eq!(resolve("sample.norm"), None);
    assert_eq!(resolve("sample.length"), Some(norm));
    assert_eq!(resolve("sample.ancestor_base"), None);
    assert!(i.store().record(&base).unwrap().is_some());
    assert!(!i.store().methods(&ancestor).unwrap().contains(&base));
    let twin = resolve("sample.twin").unwrap();
    assert!(
        i.store()
            .methods(&twin)
            .unwrap()
            .contains(&resolve("sample.twins").unwrap())
    );
    assert!(w.targets.iter().any(|t| t.0 == "sample.double"), "{w:?}");
    // The removed rule's old content is still reachable; the edited
    // definition supersedes the old one.
    let g = around(&i, &Key::Content(old_double), Direction::In);
    assert!(g.iter().any(|e| e.kind == "sophia:Supersedes"), "{g:?}");

    // The new export proposes back unchanged, with the returned token.
    let e = i.export("sample").unwrap();
    assert_eq!(e.token, w.version);
    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}\n{}", e.text);
    let seq = i.store().last_seq().unwrap();
    i.accept_text("sample", &e.text, e.token).unwrap();
    assert_eq!(i.store().last_seq().unwrap(), seq);
}

/// SPEC-010 §8: a name that goes while its content is still used is a
/// warning.
fn an_accept_warns_about_a_dangling_name<B: Backend + Sync>(i: Interface<B>) {
    let e = i.export("sample").unwrap();
    let (_, a, b) = e
        .spans
        .iter()
        .find(|s| s.0 == "sample.add")
        .unwrap()
        .clone();
    let text = format!("{}{}", &e.text[..a as usize], &e.text[b as usize..]);
    // `add_test` stays and still calls `add`.
    let w = i.accept_text("sample", &text, e.token).unwrap();
    assert!(i.store().resolve("sample.add").unwrap().is_none());
    assert!(
        w.warnings.iter().any(|d| d.message.contains("sample.add`")),
        "{w:?}"
    );
    assert!(!w.stale_dependants.is_empty());
}

/// SR-155: an accept removes the names a text dropped, not the ones the
/// export never wrote into it.
fn an_accept_keeps_what_the_export_leaves_out<B: Backend + Sync>(i: Interface<B>) {
    let store = i.store();
    store
        .new_nominal(sophialang_core::LANG, "abstract", "sample.g")
        .unwrap();
    store.rename("sample.add", "sample.`plus`", None).unwrap();
    store.rename("sample.odd", "other.odd", None).unwrap();
    let e = i.export("sample").unwrap();
    assert_eq!(e.left_out.len(), 3, "{:?}", e.left_out);
    let seq = store.last_seq().unwrap();
    i.accept_text("sample", &e.text, e.token).unwrap();
    for (name, why) in &e.left_out {
        assert!(store.resolve(name).unwrap().is_some(), "{name} ({why:?})");
    }
    assert_eq!(store.last_seq().unwrap(), seq);
}

/// How many `comments` annotations the store holds.
fn comment_sets<B: Backend + Sync>(i: &Interface<B>) -> usize {
    i.store()
        .read(|tx| {
            let mut n = 0;
            for id in tx.annotation_ids()? {
                n += usize::from(tx.annotation(&id)?.is_some_and(|a| a.kind == "comments"));
            }
            Ok(n)
        })
        .unwrap()
}

/// B-041: a comment in a body is kept by a save, shown again, part of the
/// token, and follows a rename.
fn a_body_comment_round_trips<B: Backend + Sync>(i: Interface<B>) {
    let key = Key::name("sample.double");
    let (text, token) = i.fetch_text(&key).unwrap();
    let commented = text.replace("    x + x", "    # twice, not two\n    x + x");
    assert_ne!(commented, text);
    let before = i.store().resolve("sample.double").unwrap().unwrap().target;
    let w = i.write_text(&key, token, &commented).unwrap();
    let after = i.store().resolve("sample.double").unwrap().unwrap().target;
    assert_eq!(after, before, "a comment changes no content id");
    assert_eq!(i.fetch_text(&key).unwrap(), (commented.clone(), w.version));
    assert_ne!(w.version, token);
    let stale = i.write_text(&key, token, &commented);
    assert!(
        matches!(stale, Err(EditError::Conflict { .. })),
        "{stale:?}"
    );

    // The same text again writes nothing.
    let seq = i.store().last_seq().unwrap();
    i.write_text(&key, w.version, &commented).unwrap();
    assert_eq!(i.store().last_seq().unwrap(), seq);

    // The export holds it, and proposes back as no change.
    let e = i.export("sample").unwrap();
    assert!(e.text.contains("# twice, not two"), "{}", e.text);
    let (_, a, b) = e.spans.iter().find(|s| s.0 == "sample.double").unwrap();
    assert!(e.text[*a as usize..*b as usize].contains("twice"));
    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}");
    let changed = e.text.replace("not two", "not thrice");
    let p = i.propose_text("sample", &changed, e.token).unwrap();
    assert_eq!(p.comments, ["sample.double"]);
    let w = i.accept_text("sample", &changed, e.token).unwrap();
    assert_eq!(i.export("sample").unwrap().token, w.version);
    assert!(i.fetch_text(&key).unwrap().0.contains("not thrice"));

    // A rename keeps it, and so does an edit made without text.
    i.store()
        .rename("sample.double", "sample.twice", None)
        .unwrap();
    let (text, token) = i.fetch_text(&Key::name("sample.twice")).unwrap();
    assert!(text.contains("not thrice"), "{text}");

    // A save without the comment removes it.
    let bare: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .map(|l| format!("{l}\n"))
        .collect();
    let key = Key::name("sample.twice");
    i.write_text(&key, token, &bare).unwrap();
    assert!(!i.fetch_text(&key).unwrap().0.contains('#'));
}

/// B-132: the comments that are the namespace's and no definition's.
fn a_namespace_keeps_its_own_comments<B: Backend + Sync>(i: Interface<B>) {
    use sophialang_syntax::comments::HEAD_END;
    let e = i.export("sample").unwrap();
    let text = format!(
        "# About the sample.\n{HEAD_END}\n\n{}\n# The end.\n",
        e.text
    );
    let ids: Vec<_> = e
        .spans
        .iter()
        .map(|s| i.store().resolve(&s.0).unwrap())
        .collect();
    let p = i.propose_text("sample", &text, e.token).unwrap();
    assert_eq!(p.comments, ["sample"]);
    let remarks = p.diagnostics.iter().filter(|d| d.message.contains("`#!`"));
    assert_eq!(remarks.count(), 0, "{:?}", p.diagnostics);
    let w = i.accept_text("sample", &text, e.token).unwrap();
    let after: Vec<_> = e
        .spans
        .iter()
        .map(|s| i.store().resolve(&s.0).unwrap())
        .collect();
    let target = |n: &[Option<sophia_store::NameEntry>]| -> Vec<_> {
        n.iter().map(|n| n.as_ref().unwrap().target).collect()
    };
    assert_eq!(target(&ids), target(&after), "no content id changes");

    let held = i.export("sample").unwrap();
    assert_eq!(held.text, text);
    assert_eq!(held.token, w.version);
    assert_ne!(held.token, e.token);
    // Each span still covers its definition.
    for (was, is) in e.spans.iter().zip(&held.spans) {
        assert_eq!(
            e.text[was.1 as usize..was.2 as usize],
            held.text[is.1 as usize..is.2 as usize]
        );
    }
    let seq = i.store().last_seq().unwrap();
    i.accept_text("sample", &held.text, held.token).unwrap();
    assert_eq!(i.store().last_seq().unwrap(), seq);
    // A name's own text does not show them.
    let (one, _) = i.fetch_text(&Key::name("sample.double")).unwrap();
    assert!(!one.contains("About") && !one.contains("The end"), "{one}");

    // Without its closing line, the head is the first definition's: kept.
    let moved = held.text.replace(&format!("{HEAD_END}\n"), "");
    i.accept_text("sample", &moved, held.token).unwrap();
    let held = i.export("sample").unwrap();
    assert!(!held.text.contains(HEAD_END), "{}", held.text);
    assert!(held.text.contains("About the sample"), "{}", held.text);
    assert!(held.text.ends_with("# The end.\n"), "{}", held.text);

    // A text without them removes them.
    let bare = held.text.replace("\n# The end.\n", "");
    i.accept_text("sample", &bare, held.token).unwrap();
    assert!(!i.export("sample").unwrap().text.contains("The end"));
}

/// An edit that brings no text keeps the old version's lines, above the
/// definition.
fn an_edit_without_text_keeps_the_comments<B: Backend + Sync>(i: Interface<B>) {
    let key = Key::name("sample.double");
    let (text, token) = i.fetch_text(&key).unwrap();
    let commented = text.replace("    x + x", "    # inside\n    x + x");
    i.write_text(&key, token, &commented).unwrap();
    let n = i.store().resolve("sample.double").unwrap().unwrap();
    let other = i.store().resolve("sample.norm").unwrap().unwrap();
    let record = i.store().record(&other.target.digest()).unwrap().unwrap();
    i.store()
        .update("sample.double", &[record], 0, n.seq)
        .unwrap();
    // `norm` has no comments of its own, so the old lines move on.
    let (text, _) = i.fetch_text(&key).unwrap();
    assert!(text.starts_with("# inside\n"), "{text}");
}

/// What Sophia itself writes into a text is never the user's comment.
fn remarks_of_sophia_are_never_stored<B: Backend + Sync>(i: Interface<B>) {
    let store = i.store();
    store
        .new_nominal(sophialang_core::LANG, "abstract", "sample.g")
        .unwrap();
    store.rename("sample.add", "sample.`plus`", None).unwrap();
    store.rename("sample.odd", "other.odd", None).unwrap();
    let e = i.export("sample").unwrap();
    assert!(e.text.contains("#! "), "{}", e.text);
    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}");
    let seq = store.last_seq().unwrap();
    i.accept_text("sample", &e.text, e.token).unwrap();
    assert_eq!(store.last_seq().unwrap(), seq);
    assert_eq!(comment_sets(&i), 0);

    // A `#!` line a person wrote is reported, not dropped without a word.
    let key = Key::name("sample.double");
    let (text, token) = i.fetch_text(&key).unwrap();
    let mine = text.replace("    x + x", "    #! mine\n    x + x");
    let e = i.export("sample").unwrap();
    let whole = e.text.replace("    x + x", "    #! mine\n    x + x");
    let p = i.propose_text("sample", &whole, e.token).unwrap();
    let remarks = p.diagnostics.iter().filter(|d| d.message.contains("`#!`"));
    assert_eq!(remarks.count(), 1, "{:?}", p.diagnostics);
    let w = i.write_text(&key, token, &mine).unwrap();
    assert!(
        w.warnings.iter().any(|d| d.message.contains("`#!`")),
        "{w:?}"
    );
    assert_eq!(comment_sets(&i), 0);
}

const SHAPES: &str = "struct Circle
    r::Float64
end

function radius(c::Circle)::Float64
    match c :: Circle
        Circle(r) => r
    end
end

const unit::Circle = Circle(1.0)
";

fn a_struct_is_nominal<B: Backend + Sync>(i: Interface<B>) {
    let (key, w) = i.create_text(&Key::ns("geo"), "Circle", SHAPES).unwrap();
    assert!(w.warnings.is_empty(), "{:?}", w.warnings);
    let id = |p: &str| i.store().resolve(p).unwrap().unwrap().target;
    let circle = id("geo.Circle");
    let entity = i.store().nominal(&circle.digest()).unwrap().unwrap();
    assert_eq!(entity.kind, "struct");
    let layout = i.store().methods(&circle.digest()).unwrap();
    assert_eq!(layout.len(), 1);
    let (radius, unit) = (id("geo.radius"), id("geo.unit"));

    // Its text, with a comment on a field.
    let (text, token) = i.fetch_text(&key).unwrap();
    assert_eq!(text, "struct Circle\n    r::Float64\nend\n");
    assert_eq!(
        i.fetch_text(&Key::name("geo.radius")).unwrap().0,
        SHAPES.split("\n\n").nth(1).unwrap().to_owned() + "\n"
    );
    let commented = text.replace("    r::", "    # the radius\n    r::");
    let w = i.write_text(&key, token, &commented).unwrap();
    assert_eq!(i.fetch_text(&key).unwrap().0, commented);

    // The export holds it and proposes back as no change.
    let e = i.export("geo").unwrap();
    assert!(e.left_out.is_empty(), "{:?}", e.left_out);
    assert!(e.text.contains("struct Circle"), "{}", e.text);
    let p = i.propose_text("geo", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}");

    // Other fields: the same struct, a new layout, callers as they were.
    let wider = commented.replace("end", "    shade::Int64\nend");
    i.write_text(&key, w.version, &wider).unwrap();
    assert_eq!(id("geo.Circle"), circle);
    let now = i.store().methods(&circle.digest()).unwrap();
    assert_eq!(now.len(), 1);
    assert_ne!(now, layout);
    assert_eq!((id("geo.radius"), id("geo.unit")), (radius, unit));
    let e = i.export("geo").unwrap();
    let fewer = e.text.replace("    shade::Int64\n", "");
    i.accept_text("geo", &fewer, e.token).unwrap();
    assert_eq!(i.store().methods(&circle.digest()).unwrap(), layout);

    // A name stays the kind it is.
    for text in ["const Circle::Int64 = 1\n", "relation Circle :: Prop\n"] {
        let (_, token) = i.fetch_text(&key).unwrap();
        let r = i.write_text(&key, token, text);
        assert!(matches!(r, Err(EditError::Refused(_))), "{r:?}");
    }
}

/// An abstract type is edited as a struct is, and a struct's parent with it.
fn type_parameters_are_edited<B: Backend + Sync>(i: Interface<B>) {
    let text = "struct Dual(T<:Real) <: Real\n    value::T\n    slope::T\nend\n\ndata Maybe({A::Type})\n    none::Maybe(A)\n    some::A --> Maybe(A)\nend\n\ngeneric kind\n\nmethod kind(d::Dual(Float64))::Int64\n    1\nend\n\nmethod kind({T<:Real}, d::Dual(T))::Int64\n    2\nend\n\nfunction slope(d::Dual(Float64))::Float64\n    match d :: Dual(Float64)\n        Dual(_, _, s) => s\n    end\nend\n";
    let (_, w) = i.create_text(&Key::ns("geo"), "Dual", text).unwrap();
    assert!(w.warnings.is_empty(), "{:?}", w.warnings);
    let of = |p: &str| i.fetch_text(&Key::name(p)).unwrap();
    for part in text.split("\n\n").filter(|p| !p.contains(" kind")) {
        let name = part.split([' ', '(']).nth(1).unwrap();
        assert_eq!(of(&format!("geo.{name}")).0.trim_end(), part.trim_end());
    }
    assert!(
        of("geo.kind")
            .0
            .contains("method kind({T<:Real}, d::Dual(T))")
    );

    // Other fields, with a comment: the same struct.
    let id = || {
        i.store()
            .resolve("geo.Dual")
            .unwrap()
            .unwrap()
            .target
            .digest()
    };
    let before = id();
    let (dual, token) = of("geo.Dual");
    let kept = "struct Dual(T<:Real) <: Real\n    # at the point\n    value::T\n    slope::Vector(T)\nend\n";
    assert_ne!(kept, dual);
    i.write_text(&Key::name("geo.Dual"), token, kept).unwrap();
    assert_eq!(of("geo.Dual").0, kept);
    assert_eq!(id(), before);

    // Another list for the `data`.
    let (maybe, token) = of("geo.Maybe");
    let maybe = maybe.replace("({A::Type})", "(A<:Real)");
    i.write_text(&Key::name("geo.Maybe"), token, &maybe)
        .unwrap();
    assert_eq!(of("geo.Maybe").0, maybe);

    let e = i.export("geo").unwrap();
    assert!(e.left_out.is_empty(), "{:?}", e.left_out);
    let again = i.propose_text("geo", &e.text, e.token).unwrap();
    assert!(again.changes_nothing());
}

fn abstract_types_are_edited<B: Backend + Sync>(i: Interface<B>) {
    let text = "abstract Shape\n\nabstract Round <: Shape\n\nstruct Circle <: Round\n    r::Float64\nend\n\ngeneric name\n\nmethod name(s::Shape)::Int64\n    1\nend\n\nmethod name({T<:Round}, r::T)::Int64\n    2\nend\n";
    let (_, w) = i.create_text(&Key::ns("geo"), "Shape", text).unwrap();
    assert!(w.warnings.is_empty(), "{:?}", w.warnings);
    let id = |p: &str| i.store().resolve(p).unwrap().unwrap().target.digest();
    assert_eq!(
        i.store().nominal(&id("geo.Round")).unwrap().unwrap().kind,
        "abstract"
    );
    let of = |p: &str| i.fetch_text(&Key::name(p)).unwrap();
    assert_eq!(of("geo.Shape").0, "abstract Shape\n");
    assert_eq!(of("geo.Round").0, "abstract Round <: Shape\n");
    let (circle, token) = of("geo.Circle");
    assert_eq!(circle, "struct Circle <: Round\n    r::Float64\nend\n");
    assert!(of("geo.name").0.contains("method name({T<:Round}, r::T)"));

    // Another parent, with a comment: the same struct, a new layout.
    let before = id("geo.Circle");
    let layout = i.store().methods(&before).unwrap();
    let moved = circle
        .replace("<: Round", "<: Shape")
        .replace("    r", "    # radius\n    r");
    i.write_text(&Key::name("geo.Circle"), token, &moved)
        .unwrap();
    assert_eq!(of("geo.Circle").0, moved);
    assert_eq!(id("geo.Circle"), before);
    assert_ne!(i.store().methods(&before).unwrap(), layout);

    let e = i.export("geo").unwrap();
    assert!(e.left_out.is_empty(), "{:?}", e.left_out);
    assert!(
        i.propose_text("geo", &e.text, e.token)
            .unwrap()
            .changes_nothing()
    );
    // A rule about a stored abstract type is no member of it.
    let members = i.store().methods(&id("geo.Shape")).unwrap();
    let rule = i.create_text(&Key::ns("geo"), "shapes", "rule shapes(X) = Shape(X)\n");
    assert!(rule.is_ok(), "{rule:?}");
    assert_eq!(i.store().methods(&id("geo.Shape")).unwrap(), members);

    let (_, token) = of("geo.Shape");
    let r = i.write_text(&Key::name("geo.Shape"), token, "struct Shape\nend\n");
    let Err(EditError::Refused(why)) = r else {
        panic!("{r:?}")
    };
    assert!(why.contains("is an abstract type"), "{why}");
}

/// An operator's method for an abstract type is in that type's text, and
/// guarded by its token (B-115 with B-123).
fn abstract_types_have_the_operators_methods<B: Backend + Sync>(i: Interface<B>) {
    let plus = "method +(a::Shape, b::Shape)::Int64\n    1\nend\n";
    let itself = "method length(T<:Shape)::Int64\n    3\nend\n";
    let text = format!("abstract Shape\n\nstruct Dot <: Shape\nend\n\n{plus}\n{itself}");
    i.create_text(&Key::ns("geo"), "Shape", &text).unwrap();
    let methods = |f: &str| {
        i.store()
            .methods(&sophialang_core::samples::builtin(f))
            .unwrap()
    };
    assert_eq!((methods("+").len(), methods("length").len()), (1, 1));
    let of = |p: &str| i.fetch_text(&Key::name(p)).unwrap();
    let (shape, token) = of("geo.Shape");
    assert_eq!(shape, format!("abstract Shape\n\n{plus}\n{itself}"));
    assert_eq!(of("geo.Dot").0, "struct Dot <: Shape\nend\n");

    // Another body: a new method in the old one's place.
    let key = Key::name("geo.Shape");
    let old = methods("+");
    i.write_text(&key, token, &shape.replace("    1\n", "    2\n"))
        .unwrap();
    assert_ne!(methods("+"), old);
    assert_eq!(methods("+").len(), 1);
    // The token names the methods: what was read before is too old now.
    let late = i.write_text(&key, token, &shape);
    assert!(late.is_err(), "{late:?}");

    let e = i.export("geo").unwrap();
    assert!(e.left_out.is_empty(), "{:?}", e.left_out);
    assert_eq!(e.text.matches("method +(").count(), 1, "{}", e.text);
    assert!(
        i.propose_text("geo", &e.text, e.token)
            .unwrap()
            .changes_nothing()
    );

    // Left out of the text, a method leaves the built-in.
    let (_, token) = of("geo.Shape");
    i.write_text(&key, token, &format!("abstract Shape\n\n{itself}"))
        .unwrap();
    assert_eq!((methods("+").len(), methods("length").len()), (0, 1));
    assert_eq!(of("geo.Shape").0, format!("abstract Shape\n\n{itself}"));
}

macro_rules! both {
    ($($t:ident),*) => {
        mod sqlite { use super::*; $(#[test] fn $t() { let d = tempfile::tempdir().unwrap(); super::$t(sample(sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap())); })* }
        mod redb { use super::*; $(#[test] fn $t() { let d = tempfile::tempdir().unwrap(); super::$t(sample(sophia_store::redb_store::Redb::open(d.path().join("r")).unwrap())); })* }
        #[cfg(feature = "lmdb")]
        mod lmdb { use super::*; $(#[test] fn $t() { let d = tempfile::tempdir().unwrap(); super::$t(sample(sophia_store::lmdb_store::Lmdb::open_with_map_size(d.path().join("l"), 1 << 30).unwrap())); })* }
        #[cfg(feature = "duckdb")]
        mod duckdb { use super::*; $(#[test] fn $t() { let d = tempfile::tempdir().unwrap(); super::$t(sample(sophia_store::duckdb_store::DuckDb::open(d.path().join("d")).unwrap())); })* }
    };
}

fn all_draws_structure<B: Backend + Sync>(i: Interface<B>) {
    let g = i.all(1000).unwrap();
    assert!(!g.truncated);
    let has = |from: &Key, to: &Key, kind: &str| {
        g.edges
            .iter()
            .any(|e| &e.from == from && &e.to == to && e.kind == kind)
    };
    let id = |p: &str| Key::Content(i.store().resolve(p).unwrap().unwrap().target.digest());
    assert!(has(&Key::ns(""), &Key::ns("sample"), "Contains"));
    assert!(has(
        &Key::ns("sample"),
        &Key::name("sample.add"),
        "Contains"
    ));
    assert!(has(&Key::name("sample.add"), &id("sample.add"), "Names"));
    assert!(has(&id("sample.add"), &id("sample.Nat"), "References"));
    assert!(has(&id("sample.add_test"), &id("sample.add"), "Tests"));
    assert!(has(
        &id("sample.ancestor_base"),
        &id("sample.ancestor"),
        "MethodOf"
    ));
    assert!(
        g.nodes
            .iter()
            .any(|n| n.kind == "Directory" && n.label == "sample")
    );
    let small = i.all(5).unwrap();
    assert!(small.truncated && small.nodes.len() == 5);
}

/// SPEC-007 §8: the `query` dialect, and queries stored, printed and edited
/// as definitions through the same text operations as code.
fn queries_through_the_interface<B: Backend + Sync>(i: Interface<B>) {
    assert_eq!(Interface::<B>::classify("query"), Risk::ReadOnly);
    // The dialect: who uses `sample.add`, transitively.
    let text = r#"query users
        uses_(a, b) = refs(a, b)
        uses_(a, c) = refs(a, b) && uses_(b, c)
        select a, p where name("sample.add", t) && uses_(a, t) && name(p, a)
    end"#;
    let (table, g) = i.query(text, Default::default()).unwrap();
    assert_eq!(table.columns, vec!["a", "p"]);
    assert!(
        table
            .rows
            .iter()
            .any(|r| r[1] == sophia_store::query::Value::Text("sample.add_test".into())),
        "{table:?}"
    );
    assert!(!g.nodes.is_empty(), "id cells become nodes");

    // Stored as a definition under a name, printed back as query text.
    let (key, w) = i
        .create_text(&Key::ns("sample"), "queries/users", text)
        .unwrap();
    assert_eq!(key, Key::name("sample.queries.users"));
    let (printed, token) = i.fetch_text(&key).unwrap();
    assert_eq!(token, w.version);
    assert!(printed.starts_with("query users"), "{printed}");
    let node = i.node(&Key::Content(w.targets[0].1)).unwrap().unwrap();
    assert!(
        node.props
            .contains(&("lang".into(), Prop::Text("sophia-query".into())))
    );

    // Edited through the text, with the usual token check.
    let edited = printed.replace("select a, p", "select p");
    let w2 = i.write_text(&key, token, &edited).unwrap();
    assert_ne!(
        w2.targets[0].1, w.targets[0].1,
        "an edit gives a new query id"
    );
    assert!(matches!(
        i.write_text(&key, token, &edited),
        Err(EditError::Conflict { .. })
    ));
    // Bad text is a diagnostic with a position, and nothing changes.
    match i.write_text(
        &key,
        w2.version,
        "query users
 select p where nope(p)
end",
    ) {
        Err(EditError::Diagnostics(d)) => assert!(d[0].message.contains("nope")),
        other => panic!("{other:?}"),
    }
    let (_, t3) = i.fetch_text(&key).unwrap();
    assert_eq!(t3, w2.version);
}

fn listing_skips_sub_namespaces<B: Backend + Sync>(i: Interface<B>) {
    // Paths around a namespace boundary (see the store's conformance suite).
    let paths = [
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
    let target = i
        .store()
        .resolve("sample.add")
        .unwrap()
        .unwrap()
        .target
        .digest();
    let rec = i.store().record(&target).unwrap().unwrap();
    let named: Vec<_> = paths
        .iter()
        .map(|p| (p.to_string(), 0, sophia_store::Visibility::Public))
        .collect();
    i.store().add(&[rec], &named).unwrap();
    let keys = |g: &Subgraph| {
        g.nodes
            .iter()
            .map(|n| format!("{:?}", n.key))
            .collect::<Vec<_>>()
    };
    let a = i.children(&Key::ns("a")).unwrap();
    let mut subs = ["a.b", "a.`b.c`"];
    subs.sort();
    let mut expected: Vec<String> = subs.iter().map(|p| format!("{:?}", Key::ns(p))).collect();
    let mut leaves = ["a.b", "a.b!", "a.`b.c`", "a.b0", "a.`+`"];
    leaves.sort();
    expected.extend(leaves.iter().map(|p| format!("{:?}", Key::name(p))));
    assert_eq!(
        keys(&a),
        expected,
        "sub-namespaces first, then names, each sorted"
    );
    assert_eq!(a.edges.len(), a.nodes.len());
    let root = i.children(&i.root()).unwrap();
    assert_eq!(
        names(&root),
        vec![
            "Directory:a",
            "Directory:ab",
            "Directory:sample",
            "Name:a",
            "sophia:Settings:rendering profile"
        ]
    );
    let b = i.children(&Key::ns("a.b")).unwrap();
    assert_eq!(
        keys(&b),
        vec![
            format!("{:?}", Key::ns("a.b.c")),
            format!("{:?}", Key::name("a.b.c"))
        ]
    );
}

/// A record of another language prints the source it was read from (its
/// `source-span` fact), and other foreign records print as a `#` summary.
fn foreign_records_print<B: Backend + Sync>(i: Interface<B>) {
    use sophia_hash::merkle::{component_digest, member_digest};
    use sophia_hash::{Record, Status};
    let rec = |lang: &str, kind: &str, bytes: &[u8], display: &str| {
        let component = component_digest(lang, "test@0", bytes);
        Record {
            id: member_digest(&component, 0),
            lang: lang.into(),
            normaliser: "test@0".into(),
            kind: kind.into(),
            component,
            index: 0,
            component_size: 1,
            bytes: bytes.to_vec(),
            display: display.as_bytes().to_vec(),
            status: Status::Complete,
            refs: vec![],
            nominal_refs: vec![],
        }
    };
    let text = "struct A\n    x::Int\nend\n\nstruct B\n    x::Int\nend\n";
    let src = rec("source", "source-file", text.as_bytes(), "file.jl");
    // One normal form for both structs: the name is not part of identity.
    let def = rec("julia", "struct_definition", b"struct-x-Int", "A");
    let opaque = rec("metamath", "axiom", b"|- ph", "ax-1");
    let named = [
        ("jl.A".to_string(), 1, sophia_store::Visibility::Public),
        ("jl.B".to_string(), 1, sophia_store::Visibility::Public),
        ("mm.ax1".to_string(), 2, sophia_store::Visibility::Public),
    ];
    i.store()
        .add(&[src.clone(), def.clone(), opaque], &named)
        .unwrap();
    let span = |start: u32, end: u32| {
        let v = sophia_store::SourceSpan {
            source: src.id,
            start,
            end,
        };
        sophia_store::Fact::new(
            sophia_store::SOURCE_SPAN,
            def.id,
            v.encode(),
            ("test", "0"),
            vec![],
            0,
        )
    };
    let b_at = text.find("struct B").unwrap() as u32;
    i.store()
        .record_facts(&[span(0, b_at - 2), span(b_at, text.len() as u32 - 1)])
        .unwrap();
    let (a, _) = i.fetch_text(&Key::name("jl.A")).unwrap();
    assert!(a.starts_with("#! julia struct_definition"), "{a}");
    assert!(a.contains("struct A\n    x::Int\nend"), "{a}");
    let (b, _) = i.fetch_text(&Key::name("jl.B")).unwrap();
    assert!(
        b.contains("struct B\n    x::Int\nend") && !b.contains("struct A"),
        "the span naming B: {b}"
    );
    let (m, _) = i.fetch_text(&Key::name("mm.ax1")).unwrap();
    assert!(m.lines().all(|l| l.starts_with('#')), "{m}");
    assert!(m.contains("display: ax-1"), "{m}");
}

fn diagnostics_name_tokens_as_written<B: Backend + Sync>(i: Interface<B>) {
    let (_, v) = i.fetch_text(&Key::name("sample.add")).unwrap();
    let e = i
        .write_text(
            &Key::name("sample.add"),
            v,
            "function add(a::Nat, b::Nat)::Nat\n    let y = a\n    y)\nend\n",
        )
        .unwrap_err();
    let msg = format!("{e:?}");
    assert!(
        msg.contains("(found `)`)") && !msg.contains("Sym("),
        "{msg}"
    );
}

/// SPEC-009: a folder store prints files' text, tells where it came from,
/// and refuses every edit through the interface.
fn folder_store_is_read_only_and_prints_files<B: Backend + Sync>(i: Interface<B>) {
    use sophia_hash::merkle::{component_digest, member_digest};
    let text = "struct P\n    x::Int\nend\n";
    let component = component_digest("julia", "moonkale-wp66@7", b"struct-x");
    let r = sophia_hash::Record {
        id: member_digest(&component, 0),
        lang: "julia".into(),
        normaliser: "moonkale-wp66@7".into(),
        kind: "struct_definition".into(),
        component,
        index: 0,
        component_size: 1,
        bytes: b"struct-x".to_vec(),
        display: b"P".to_vec(),
        status: sophia_hash::Status::Complete,
        refs: vec![],
        nominal_refs: vec![],
    };
    let f = sophia_store::FileIngest {
        path: "src/P.jl".into(),
        text: Some(text.into()),
        normaliser: "moonkale-wp66@7".into(),
        records: vec![r.clone()],
        spans: vec![(0, 0, text.len() as u32 - 1)],
        names: vec![("jl.Pkg.P".into(), 0)],
        ..Default::default()
    };
    i.store().set_derived().unwrap();
    i.store().replace_files(&[f]).unwrap();
    let key = Key::name("jl.Pkg.P");
    let (t, v) = i.fetch_text(&key).unwrap();
    assert!(
        t.contains("from src/P.jl") && t.contains("struct P\n    x::Int\nend"),
        "{t}"
    );
    let ts = i.text_source(&key).unwrap().unwrap();
    assert_eq!(ts.path, "src/P.jl");
    assert_eq!(
        ts.source,
        sophia_store::folder::source_record("src/P.jl", text).id,
        "the caller's stale check"
    );
    assert!(matches!(
        i.write_text(&key, v, &t),
        Err(EditError::Refused(_))
    ));
    assert!(matches!(
        i.create_dir(&i.root(), "x"),
        Err(EditError::Refused(_))
    ));
    assert!(matches!(i.delete(&key), Err(EditError::Refused(_))));
    let (st, sv) = i.fetch_text(&Key::settings()).unwrap();
    assert!(matches!(
        i.write_text(&Key::settings(), sv, &st),
        Err(EditError::Refused(_))
    ));
}

/// SPEC-010 §2: in a store-truth folder, a name a file lays out is edited
/// through the file; the error names the file and its current token.
/// sophialang names stay editable.
fn store_truth_folder_routes_laid_out_names_through_files<B: Backend + Sync>(i: Interface<B>) {
    use sophia_hash::merkle::{component_digest, member_digest};
    let text = "struct P\n    x::Int\nend\n";
    let component = component_digest("julia", "moonkale-wp66@7", b"struct-x");
    let r = sophia_hash::Record {
        id: member_digest(&component, 0),
        lang: "julia".into(),
        normaliser: "moonkale-wp66@7".into(),
        kind: "struct_definition".into(),
        component,
        index: 0,
        component_size: 1,
        bytes: b"struct-x".to_vec(),
        display: b"P".to_vec(),
        status: sophia_hash::Status::Complete,
        refs: vec![],
        nominal_refs: vec![],
    };
    let f = sophia_store::FileIngest {
        path: "src/P.jl".into(),
        text: Some(text.into()),
        normaliser: "moonkale-wp66@7".into(),
        records: vec![r],
        spans: vec![(0, 0, text.len() as u32 - 1)],
        names: vec![("jl.Pkg.P".into(), 0)],
        ..Default::default()
    };
    i.store().replace_files_checked(&[(f, 0)]).unwrap();
    let token = i.store().file_token("src/P.jl").unwrap();
    let key = Key::name("jl.Pkg.P");
    let laid_out = |r: std::result::Result<(), EditError>| match r {
        Err(EditError::Store(sophia_store::StoreError::LaidOut { path, token: t })) => {
            assert_eq!((path.as_str(), t), ("src/P.jl", token))
        }
        other => panic!("expected LaidOut: {other:?}"),
    };
    let (t, v) = i.fetch_text(&key).unwrap();
    laid_out(i.write_text(&key, v, &t).map(|_| ()));
    laid_out(i.rename(&key, "jl/Pkg/Q").map(|_| ()));
    laid_out(i.delete(&key));
    assert!(
        i.store().resolve("jl.Pkg.P").unwrap().is_some(),
        "nothing changed"
    );
    // sophialang names: editable as before.
    let (t, v) = i.fetch_text(&Key::name("sample.double")).unwrap();
    i.write_text(&Key::name("sample.double"), v, &t.replace("x + x", "2 * x"))
        .unwrap();
}

/// Option C (Daniel, 2026-10-29): saving text whose reference now points
/// at other content than at the last save warns, and does not conflict.
fn a_moved_reference_warns_on_save<B: Backend + Sync>(i: Interface<B>) {
    i.create_text(
        &Key::ns("sample"),
        "helper",
        "function helper(x::Int64)::Int64\n    x\nend\n",
    )
    .unwrap();
    let (_, w) = i
        .create_text(
            &Key::ns("sample"),
            "user",
            "function user(x::Int64)::Int64\n    helper(x)\nend\n",
        )
        .unwrap();
    assert!(w.warnings.is_empty(), "{:?}", w.warnings);
    let (user_text, v) = i.fetch_text(&Key::name("sample.user")).unwrap();
    // Someone else changes `helper`.
    let (t, hv) = i.fetch_text(&Key::name("sample.helper")).unwrap();
    i.write_text(
        &Key::name("sample.helper"),
        hv,
        &t.replace("    x\n", "    x + x\n"),
    )
    .unwrap();
    // Saving `user`'s unchanged text takes the new `helper`, with a warning.
    let w = i
        .write_text(&Key::name("sample.user"), v, &user_text)
        .unwrap();
    assert_eq!(w.warnings.len(), 1, "{:?}", w.warnings);
    assert!(
        w.warnings[0].message.contains("`sample.helper`"),
        "{}",
        w.warnings[0].message
    );
    // Saving again: nothing moved since.
    let (t, v) = i.fetch_text(&Key::name("sample.user")).unwrap();
    assert!(
        i.write_text(&Key::name("sample.user"), v, &t)
            .unwrap()
            .warnings
            .is_empty()
    );
}

/// Codex review of SPEC-010 (2026-10-28): a generic function's name, and a
/// recursive group's other names, are laid out too.
fn generic_and_group_names_route_through_files<B: Backend + Sync>(i: Interface<B>) {
    use sophia_hash::merkle::{component_digest, member_digest};
    let laid_out = |r: std::result::Result<(), EditError>, file: &str| match r {
        Err(EditError::Store(sophia_store::StoreError::LaidOut { path, .. })) => {
            assert_eq!(path, file)
        }
        other => panic!("expected LaidOut: {other:?}"),
    };
    // A file contributing a method of `jl.Pkg.g`.
    let text = "g(x) = 0\n";
    let component = component_digest("julia", "moonkale-wp66@7", b"g-0");
    let r = sophia_hash::Record {
        id: member_digest(&component, 0),
        lang: "julia".into(),
        normaliser: "moonkale-wp66@7".into(),
        kind: "function_definition".into(),
        component,
        index: 0,
        component_size: 1,
        bytes: b"g-0".to_vec(),
        display: b"g".to_vec(),
        status: sophia_hash::Status::Complete,
        refs: vec![],
        nominal_refs: vec![],
    };
    let f = sophia_store::FileIngest {
        path: "src/g.jl".into(),
        text: Some(text.into()),
        normaliser: "moonkale-wp66@7".into(),
        records: vec![r],
        spans: vec![(0, 0, text.len() as u32 - 1)],
        generics: vec![sophia_store::FileGeneric {
            path: "jl.Pkg.g".into(),
            lang: "julia".into(),
            members: vec![0],
        }],
        ..Default::default()
    };
    i.store().replace_files_checked(&[(f, 0)]).unwrap();
    laid_out(
        i.rename(&Key::name("jl.Pkg.g"), "jl/Pkg/h").map(|_| ()),
        "src/g.jl",
    );
    laid_out(i.delete(&Key::name("jl.Pkg.g")), "src/g.jl");
    // A rule whose head is that generic function would add a method to it.
    let (t, _) = i.fetch_text(&Key::name("sample.ancestor_base")).unwrap();
    let rule = t
        .replace("ancestor_base", "into_g")
        .replacen("ancestor(", "jl.Pkg.g(", 1);
    let before = i
        .store()
        .methods(
            &i.store()
                .resolve("jl.Pkg.g")
                .unwrap()
                .unwrap()
                .target
                .digest(),
        )
        .unwrap();
    laid_out(
        i.create_text(&Key::ns("sample"), "into_g", &rule)
            .map(|_| ()),
        "src/g.jl",
    );
    assert_eq!(
        i.store()
            .methods(
                &i.store()
                    .resolve("jl.Pkg.g")
                    .unwrap()
                    .unwrap()
                    .target
                    .digest()
            )
            .unwrap(),
        before
    );
    // `sample.odd` laid out by a file; an edit of `sample.even` that also
    // changes `odd` is refused, though `even` itself is not laid out.
    let odd = i
        .store()
        .resolve("sample.odd")
        .unwrap()
        .unwrap()
        .target
        .digest();
    let odd_record = i.store().record(&odd).unwrap().unwrap();
    i.store().remove("sample.odd", None).unwrap();
    let f = sophia_store::FileIngest {
        path: "src/odd.sl".into(),
        text: Some("odd".into()),
        normaliser: "moonkale-wp66@7".into(),
        records: vec![odd_record],
        spans: vec![(0, 0, 3)],
        names: vec![("sample.odd".into(), 0)],
        ..Default::default()
    };
    i.store().replace_files_checked(&[(f, 0)]).unwrap();
    let (t, v) = i.fetch_text(&Key::name("sample.even")).unwrap();
    assert!(t.contains("zero => false"), "{t}");
    laid_out(
        i.write_text(
            &Key::name("sample.even"),
            v,
            &t.replace("zero => false", "zero => false == false"),
        )
        .map(|_| ()),
        "src/odd.sl",
    );
    assert_eq!(
        i.store()
            .resolve("sample.odd")
            .unwrap()
            .unwrap()
            .target
            .digest(),
        odd,
        "nothing changed"
    );
}

/// SPEC-010 §4: a namespace exports as one file, in name order, each name's
/// span holding its printed text; the token follows the names' tokens, and
/// saving a span's text back changes nothing.
fn a_namespace_exports_as_one_file<B: Backend + Sync>(i: Interface<B>) {
    // A second name of a recursive group's member (Codex review): it cannot
    // be defined again in the text, so it is listed as an alias.
    let even = i.store().resolve("sample.even").unwrap().unwrap().target;
    i.store()
        .alias("sample.also_even", even, sophia_store::Visibility::Public)
        .unwrap();
    let e = i.export("sample").unwrap();
    // A relation's signature with a name of its own prints as the relation:
    // listed as an alias of the relation's name, not printed twice. Both
    // sample signatures are `Nat --> Nat --> Prop`, one record in both
    // relations, so both alias the smaller relation name.
    let pairs = [
        ("sample.ancestor_sig", "sample.ancestor"),
        ("sample.even", "sample.also_even"),
        ("sample.parent_sig", "sample.ancestor"),
    ];
    assert_eq!(
        e.aliases,
        pairs.map(|(a, b)| (a.to_string(), b.to_string())).to_vec()
    );
    assert_eq!(e.namespace, "sample");
    let names: Vec<&str> = e.spans.iter().map(|(n, _, _)| n.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "name order");
    assert!(names.contains(&"sample.double") && names.contains(&"sample.add"));
    for (n, a, b) in &e.spans {
        let printed = i.fetch_text(&Key::name(n)).unwrap().0;
        assert_eq!(&e.text[*a as usize..*b as usize], printed, "{n}");
    }
    assert_eq!(i.export("sample").unwrap(), e, "deterministic");
    // Saving the exported text back writes nothing.
    let seq = i.store().last_seq().unwrap();
    let (n, a, b) = e
        .spans
        .iter()
        .find(|(n, _, _)| n == "sample.double")
        .unwrap();
    let (_, v) = i.fetch_text(&Key::name(n)).unwrap();
    i.write_text(&Key::name(n), v, &e.text[*a as usize..*b as usize])
        .unwrap();
    assert_eq!(i.store().last_seq().unwrap(), seq);
    // An edit changes the token.
    let (t, v) = i.fetch_text(&Key::name("sample.double")).unwrap();
    i.write_text(&Key::name("sample.double"), v, &t.replace("x + x", "2 * x"))
        .unwrap();
    assert_ne!(i.export("sample").unwrap().token, e.token);
}

/// SPEC-010 §5 and acceptance 3: an exported file proposed back unchanged
/// changes nothing; an outside edit is reported as names and memberships,
/// with the ids an edit through the interface stores, and nothing is written.
fn an_exported_file_proposes_back<B: Backend + Sync>(i: Interface<B>) {
    let even = i.store().resolve("sample.even").unwrap().unwrap().target;
    i.store()
        .alias("sample.also_even", even, sophia_store::Visibility::Public)
        .unwrap();
    let e = i.export("sample").unwrap();
    let seq = i.store().last_seq().unwrap();

    // Acceptance 3: the export, proposed back, changes no name.
    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    assert!(p.changes_nothing(), "{p:?}");
    assert!(!p.proposal.files[0].text_changed);
    assert_eq!(p.proposal.files[0].path, "sample");

    // An edit, a removal and an addition.
    let (n, a, b) = e
        .spans
        .iter()
        .find(|(n, _, _)| n == "sample.double")
        .unwrap()
        .clone();
    let double = &e.text[a as usize..b as usize];
    assert!(double.contains("x + x"), "{double}");
    let (dn, da, db) = e
        .spans
        .iter()
        .find(|(n, _, _)| n == "sample.add_test")
        .unwrap()
        .clone();
    let mut edited = e
        .text
        .replacen(double, &double.replace("x + x", "2 * x"), 1);
    let removed = &e.text[da as usize..db as usize];
    edited = edited.replacen(removed, "", 1);
    edited.push_str("\nfunction triple(x::Nat)::Nat\n    x + x + x\nend\n");
    let p = i.propose_text("sample", &edited, e.token).unwrap();
    assert!(
        p.proposal.error.is_none() && p.proposal.conflicts.is_empty(),
        "{p:?}"
    );
    let f = &p.proposal.files[0];
    assert!(f.text_changed);
    assert_eq!(
        f.names_retargeted
            .iter()
            .map(|(n, _, _)| n.as_str())
            .collect::<Vec<_>>(),
        vec!["sample.double"],
        "{f:?}"
    );
    assert_eq!(
        f.names_removed
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        vec![dn.as_str()],
        "{f:?}"
    );
    assert_eq!(
        f.names_added
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        vec!["sample.triple"],
        "{f:?}"
    );
    assert!(!p.changes_nothing());
    let report = p.proposal.report.as_ref().unwrap();
    assert_eq!(
        (report.names_added, report.names_moved, report.names_removed),
        (1, 1, 1)
    );
    assert_eq!(
        i.store().last_seq().unwrap(),
        seq,
        "a proposal writes nothing"
    );

    // The proposed ids are the ones an edit stores.
    let (t, v) = i.fetch_text(&Key::name(&n)).unwrap();
    let w = i
        .write_text(&Key::name(&n), v, &t.replace("x + x", "2 * x"))
        .unwrap();
    let stored = w.targets.iter().find(|(p, _)| *p == n).unwrap().1;
    assert_eq!(f.names_retargeted[0].2, stored);
    let (_, w) = i
        .create_text(
            &Key::ns("sample"),
            "triple",
            "function triple(x::Nat)::Nat\n    x + x + x\nend\n",
        )
        .unwrap();
    assert_eq!(f.names_added[0].1, w.targets[0].1);

    // The store moved on: the old token conflicts, the new one does not.
    let p = i.propose_text("sample", &e.text, e.token).unwrap();
    let now = i.export("sample").unwrap();
    assert_eq!(
        p.proposal.conflicts,
        vec![("sample".to_string(), e.token, now.token)]
    );
    assert!(!p.changes_nothing());
    assert!(
        i.propose_text("sample", &now.text, now.token)
            .unwrap()
            .changes_nothing()
    );

    // A parse error is reported as diagnostics, with no file.
    let p = i
        .propose_text("sample", "function broken(\n", now.token)
        .unwrap();
    assert!(p.proposal.files.is_empty());
    assert!(
        p.diagnostics.iter().any(|d| d.severity == Severity::Error),
        "{p:?}"
    );
    assert!(!p.changes_nothing());
}

/// A name the file does not hold is refused as an edit would refuse it:
/// a query in the namespace is not part of its export.
fn a_proposal_refuses_names_outside_the_file<B: Backend + Sync>(i: Interface<B>) {
    let q = "query users\n    select p where name(p, a)\nend";
    i.create_text(&Key::ns("sample"), "users", q).unwrap();
    let e = i.export("sample").unwrap();
    assert!(!e.spans.iter().any(|(n, _, _)| n == "sample.users"));
    let text = format!("{}\nfunction users(x::Nat)::Nat\n    x\nend\n", e.text);
    let p = i.propose_text("sample", &text, e.token).unwrap();
    assert!(
        matches!(&p.proposal.error, Some(sophia_store::StoreError::NameClaimed { name, .. }) if name == "sample.users"),
        "{p:?}"
    );
    assert!(!p.changes_nothing());
}

/// Fable S-9: deleting a namespace removes its empty sub-namespaces too, and
/// a name equal to the namespace's path does not block the deletion.
fn deleting_a_namespace_removes_sub_namespaces<B: Backend + Sync>(i: Interface<B>) {
    let a = i.create_dir(&i.root(), "a").unwrap();
    let ab = i.create_dir(&a, "b").unwrap();
    i.create_dir(&ab, "c").unwrap();
    i.delete(&a).unwrap();
    assert!(
        i.node(&Key::ns("a.b")).unwrap().is_none(),
        "a.b outlived its parent"
    );
    assert!(
        i.node(&Key::ns("a.b.c")).unwrap().is_none(),
        "a.b.c outlived its parent"
    );
    assert!(
        !i.all(1000).unwrap().nodes.iter().any(|n| n.key == ab),
        "all() still lists a.b"
    );
    // A namespace `sample.add` beside the name `sample.add`.
    let d = i.create_dir(&Key::ns("sample"), "add").unwrap();
    i.delete(&d).unwrap();
    assert!(
        i.store().resolve("sample.add").unwrap().is_some(),
        "the name stays"
    );
    // A namespace holding names is still refused, also when a name equals its path.
    assert!(matches!(
        i.delete(&Key::ns("sample")),
        Err(EditError::Refused(_))
    ));
    i.create_text(&i.root(), "e", "const e::Int64 = 1\n")
        .unwrap();
    let e = i.create_dir(&i.root(), "e").unwrap();
    i.create_text(&e, "f", "const f::Int64 = 2\n").unwrap();
    assert!(
        matches!(i.delete(&e), Err(EditError::Refused(_))),
        "e.f lies inside e"
    );
    // A sibling whose path starts with the same letters survives; a backquoted
    // segment with a dot inside is removed with its parent.
    let g = i.create_dir(&i.root(), "g").unwrap();
    let gh = i.create_dir(&i.root(), "gh").unwrap();
    let quoted = i.create_dir(&g, "`h.i`").unwrap();
    i.create_dir(&quoted, "j").unwrap();
    i.delete(&g).unwrap();
    assert!(i.node(&gh).unwrap().is_some(), "gh is not inside g");
    assert!(
        i.node(&quoted).unwrap().is_none(),
        "{quoted:?} outlived its parent"
    );
    // The root is not deleted.
    assert!(matches!(i.delete(&i.root()), Err(EditError::Refused(_))));
}

/// Fable S-9 (Codex's review): the root of a store without names is not deleted.
#[test]
fn the_root_namespace_is_not_deleted() {
    let d = tempfile::tempdir().unwrap();
    let i = Interface::open(
        sophia_store::sqlite::Sqlite::open(d.path().join("s")).unwrap(),
        "daniel",
    )
    .unwrap();
    let a = i.create_dir(&i.root(), "a").unwrap();
    assert!(matches!(i.delete(&i.root()), Err(EditError::Refused(_))));
    assert!(i.node(&a).unwrap().is_some());
}

/// Fable S-11: a fact removed by `replace_files` reaches the change feed
/// with its id, as an added fact does.
fn a_removed_fact_reaches_the_feed_with_its_key<B: Backend + Sync>(i: Interface<B>) {
    use sophia_hash::merkle::{component_digest, member_digest};
    let text = "struct P\n    x::Int\nend\n";
    let component = component_digest("julia", "moonkale-wp66@7", b"struct-x");
    let r = sophia_hash::Record {
        id: member_digest(&component, 0),
        lang: "julia".into(),
        normaliser: "moonkale-wp66@7".into(),
        kind: "struct_definition".into(),
        component,
        index: 0,
        component_size: 1,
        bytes: b"struct-x".to_vec(),
        display: b"P".to_vec(),
        status: sophia_hash::Status::Complete,
        refs: vec![],
        nominal_refs: vec![],
    };
    let fact = sophia_store::Fact::new("test-fact", r.id, b"1".to_vec(), ("test", "0"), vec![], 0);
    let file = |facts: Vec<sophia_store::Fact>| sophia_store::FileIngest {
        path: "src/P.jl".into(),
        text: Some(text.into()),
        normaliser: "moonkale-wp66@7".into(),
        records: vec![r.clone()],
        spans: vec![(0, 0, text.len() as u32 - 1)],
        names: vec![("jl.Pkg.P".into(), 0)],
        facts,
        ..Default::default()
    };
    i.store().set_derived().unwrap();
    i.store()
        .replace_files(&[file(vec![fact.clone()])])
        .unwrap();
    let start = i.store().last_seq().unwrap();
    let report = i.store().replace_files(&[file(vec![])]).unwrap();
    assert_eq!(report.facts_removed, 1);
    let (changes, _, _) = i.changes_since(start, 100).unwrap();
    let removed = changes
        .iter()
        .find(|c| c.op == "fact")
        .expect("a fact change");
    assert_eq!(removed.keys, vec![Key::Content(fact.id)]);
}

both!(
    a_struct_is_nominal,
    type_parameters_are_edited,
    abstract_types_are_edited,
    abstract_types_have_the_operators_methods,
    annotations_are_nodes_with_their_edges,
    annotations_say_who_checked_and_of_which_version,
    deleting_a_namespace_removes_sub_namespaces,
    a_removed_fact_reaches_the_feed_with_its_key,
    an_exported_file_proposes_back,
    a_proposal_refuses_names_outside_the_file,
    a_moved_reference_warns_on_save,
    store_truth_folder_routes_laid_out_names_through_files,
    generic_and_group_names_route_through_files,
    a_namespace_exports_as_one_file,
    all_draws_structure,
    group_members_cannot_be_overwritten_silently,
    folder_store_is_read_only_and_prints_files,
    listing_skips_sub_namespaces,
    foreign_records_print,
    diagnostics_name_tokens_as_written,
    browsing,
    editing,
    renaming_and_feed,
    profiles_switch,
    creating,
    queries_through_the_interface,
    annotation_edges_from_every_subject,
    edges_from_both_ends,
    a_name_keeps_its_kind,
    a_rule_leaves_its_old_relation,
    a_created_definition_has_its_token,
    an_export_always_proposes_back,
    an_accept_applies_the_proposal,
    an_accept_warns_about_a_dangling_name,
    an_export_lists_what_it_leaves_out,
    an_accept_keeps_what_the_export_leaves_out,
    a_body_comment_round_trips,
    a_namespace_keeps_its_own_comments,
    an_edit_without_text_keeps_the_comments,
    remarks_of_sophia_are_never_stored
);

trait OtherReader {
    fn open_existing_for_test(i: &Self, reader: &str) -> String;
}

impl<B: Backend + Sync> OtherReader for Interface<B> {
    /// What another reader sees for `sample.add` (same store).
    fn open_existing_for_test(i: &Self, reader: &str) -> String {
        let prof =
            sophia_interface::profiles::profile_name_for(i.store(), reader, "sample", "sophialang")
                .unwrap();
        assert_eq!(prof, "julia");
        let p = sophia_interface::profiles::profile(i.store(), &prof).unwrap();
        assert_eq!(p.kw_function, "function");
        "function add".into()
    }
}

fn group_members_cannot_be_overwritten_silently<B: Backend + Sync>(i: Interface<B>) {
    // Two views: one fetched `even` (which prints odd too), then someone edits `odd`.
    let (even_text, token) = i.fetch_text(&Key::name("sample.even")).unwrap();
    let (odd_text, odd_token) = i.fetch_text(&Key::name("sample.odd")).unwrap();
    assert_eq!(
        token,
        i.fetch_text(&Key::name("sample.even")).unwrap().1,
        "tokens are stable"
    );
    i.write_text(
        &Key::name("sample.odd"),
        odd_token,
        &odd_text.replace("zero => false", "zero => false == false"),
    )
    .unwrap();
    // The first view's save must not clobber the edit of `odd`.
    let r = i.write_text(
        &Key::name("sample.even"),
        token,
        &even_text.replace("zero => true", "zero => true == true"),
    );
    assert!(matches!(r, Err(EditError::Conflict { .. })), "{r:?}");
    // A profile switch alone does not invalidate a fetched text: it parses the same.
    let (t, tok) = i.fetch_text(&Key::name("sample.add")).unwrap();
    let (_, sv) = i.fetch_text(&Key::settings()).unwrap();
    i.write_text(&Key::settings(), sv, "based_on = rust\n")
        .unwrap();
    let w = i.write_text(&Key::name("sample.add"), tok, &t).unwrap();
    assert!(w.targets.iter().any(|(p, _)| p == "sample.add"));
}

/// WP-19: what an annotation's node says of its check and its subjects. A
/// checked claim stays checked when its subject is replaced, and says it is
/// about an earlier version.
fn annotations_say_who_checked_and_of_which_version<B: Backend + Sync>(i: Interface<B>) {
    let digest = |name: &str| {
        let found = i.store().resolve(name).unwrap().unwrap();
        found.target.digest()
    };
    let add = digest("sample.add");
    let mut proof = sophia_store::Annotation::new(
        "proof",
        vec![add],
        b"certificate".to_vec(),
        Some(("kernel", "3")),
    );
    let claim =
        sophia_store::Annotation::new("doc", vec![add], b"adds".to_vec(), Some(("ann", "1")));
    proof.status = "checked".into();
    // About the claim, which has no name and nothing later: not superseded.
    let mut about = sophia_store::Annotation::new("note", vec![claim.id], Vec::new(), None);
    about.status = String::new();
    i.store()
        .annotate_many(&[proof.clone(), claim.clone(), about.clone()])
        .unwrap();

    let props = |id| {
        let node = i.node(&Key::Content(id)).unwrap().unwrap();
        (
            node.label,
            node.props
                .into_iter()
                .collect::<std::collections::HashMap<_, _>>(),
        )
    };
    let text = |s: &str| Some(Prop::Text(s.into()));
    let (label, p) = props(proof.id);
    assert!(label.starts_with("proof (checked) "), "{label}");
    assert_eq!(p.get("checker").cloned(), text("kernel"));
    assert_eq!(p.get("checker_version").cloned(), text("3"));
    assert_eq!(p.get("subjects").cloned(), text("sample.add"));
    assert_eq!(p.get("superseded"), None);
    assert!(!p.values().any(|v| *v == Prop::Text("certificate".into())));
    let (_, p) = props(claim.id);
    assert_eq!(p.get("asserted_by").cloned(), text("ann"));
    assert_eq!(p.get("checker"), None);
    assert_eq!(p.get("checker_version"), None);
    let (label, p) = props(about.id);
    assert!(label.starts_with("note (unknown) "), "{label}");
    assert_eq!(p.get("superseded"), None);

    // A new version of `add` takes its name.
    let (source, token) = i.fetch_text(&Key::name("sample.add")).unwrap();
    let changed = source.replace("zero => ", "zero => succ(zero) + ");
    assert_ne!(changed, source, "{source}");
    i.write_text(&Key::name("sample.add"), token, &changed)
        .unwrap();
    assert_ne!(digest("sample.add"), add);
    let (label, p) = props(proof.id);
    assert!(
        label.starts_with("proof (checked, earlier version) "),
        "{label}"
    );
    assert_eq!(p.get("status").cloned(), text("checked"));
    assert_eq!(p.get("superseded"), Some(&Prop::Bool(true)));
    assert_eq!(p.get("earlier_version_of").cloned(), text("sample.add"));
    assert_eq!(p.get("subjects").cloned(), text(&add.short(8)));
}

/// Gemini review G-BUG-13: an annotation is a node (SPEC-004 §2), so its
/// `Annotates` edge survives `neighbours` and `all`.
fn annotations_are_nodes_with_their_edges<B: Backend + Sync>(i: Interface<B>) {
    let add = i
        .store()
        .resolve("sample.add")
        .unwrap()
        .unwrap()
        .target
        .digest();
    let a = sophia_store::Annotation::new("doc", vec![add], b"adds".to_vec(), None);
    i.store().annotate(&a).unwrap();
    let ak = Key::Content(a.id);
    let annotates = EdgeView {
        from: ak.clone(),
        to: Key::Content(add),
        kind: "Annotates".into(),
        props: vec![],
    };
    let node = i.node(&ak).unwrap().expect("the annotation is a node");
    assert_eq!(node.kind, "Annotation");
    assert!(
        node.props
            .contains(&("sophia_kind".into(), Prop::Text("doc".into()))),
        "{node:?}"
    );
    assert!(
        node.props
            .contains(&("status".into(), Prop::Text("asserted".into()))),
        "{node:?}"
    );
    let incoming = i
        .neighbours(&Key::Content(add), 1, Direction::In, 100)
        .unwrap();
    assert!(incoming.nodes.iter().any(|n| n.key == ak), "{incoming:?}");
    assert!(incoming.edges.contains(&annotates), "{incoming:?}");
    let outgoing = i.neighbours(&ak, 1, Direction::Out, 100).unwrap();
    assert!(outgoing.edges.contains(&annotates), "{outgoing:?}");
    let all = i.all(10_000).unwrap();
    assert!(all.nodes.iter().any(|n| n.key == ak));
    assert!(all.edges.contains(&annotates));
}

/// `@index` is read as it was printed: the reader's profile says where
/// positions start, and the id is that of the offset (B-042).
#[test]
fn a_position_is_counted_as_the_reader_counts() {
    let dir = tempfile::tempdir().unwrap();
    let i = Interface::open(
        sophia_store::sqlite::Sqlite::open(dir.path().join("s")).unwrap(),
        "daniel",
    )
    .unwrap();
    let library = "data Index :: Type\n    offset :: Int64 --> Index\nend\n";
    i.create_text(&Key::ns("std.index"), "Index", library)
        .unwrap();
    let (key, _) = i
        .create_text(
            &Key::ns("x"),
            "third",
            "const third::std.index.Index = @index(3)\n",
        )
        .unwrap();
    let id = i.store().resolve("x.third").unwrap().unwrap().target;
    let julia = i.fetch_text(&key).unwrap();
    assert!(julia.0.contains("@index(3)"), "{}", julia.0);
    profiles::set_reader_profile(i.store(), "daniel", "default", "rust").unwrap();
    let rust = i.fetch_text(&key).unwrap();
    assert!(rust.0.contains("@index(2)"), "{}", rust.0);
    i.write_text(&key, rust.1, &rust.0).unwrap();
    assert_eq!(i.store().resolve("x.third").unwrap().unwrap().target, id);
}
