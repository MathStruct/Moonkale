//! SPEC-012's acceptance 1 to 5: a tree of `.sph` files as a store.

use std::collections::BTreeMap;

use proptest::prelude::*;
use sophia_build::{BuildError, Config, Plan, Tree};
use sophia_interface::{EditError, Interface, Key};
use sophia_store::sqlite::Sqlite;
use sophia_store::{Backend, Store, StoreError};
use sophialang_core::{Definition, normalise_batch};
use sophialang_syntax::{EmptyEnv, Limits, parse_text};

const CONFIG: &str = r#"
format = 1
stage = "growing"

[identity]
normaliser = "sophialang-core@1"
types = ["AbstractFloat", "Any", "Bool", "Char", "Float64", "Int64", "Integer", "Matrix", "Nothing", "Number", "Ptr", "Real", "String", "UInt64", "Vector"]
functions = ["+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "getindex", "length", "map", "reshape", "size", "vect"]
prims = { add_int = "Int64 --> Int64 --> Int64" }

[syntax]
function = "function"
blocks = "end"
annotation = "::"

[syntax.operators]
"==" = "comparison"
"!=" = "comparison"
"<" = "comparison"
"<=" = "comparison"
">" = "comparison"
">=" = "comparison"
"+" = "sum"
"-" = "sum"
"*" = "product"
"/" = "product"
"#;

const NAT: &str = "# The numbers.
namespace std.nat

data Nat :: Type
    zero :: Nat
    succ :: Nat --> Nat
end
";

const PARITY: &str = "
namespace std.parity

function even(n::nat.Nat)::Bool
    match n :: nat.Nat
        zero => true
        succ(k) => odd(k)
    end
end
";

const ODD: &str = "namespace std.parity
function odd(n::nat.Nat)::Bool
    match n :: nat.Nat
        zero => false
        succ(k) => even(k)
    end
end
";

const FAMILY: &str = "namespace family
relation parent :: Int64 --> Int64 --> Prop
relation ancestor :: Int64 --> Int64 --> Prop
rule ancestor_base(X, Y) = ancestor(X, Y) :- parent(X, Y)
rule ancestor_step(X, Y, Z) = ancestor(X, Z) :- parent(X, Y), ancestor(Y, Z)
";

fn tree(files: &[(&str, &str)]) -> Tree {
    Tree {
        config: CONFIG.into(),
        files: files
            .iter()
            .map(|(p, t)| (p.to_string(), t.to_string()))
            .collect(),
    }
}

fn all() -> Tree {
    tree(&[
        ("nat.sph", NAT),
        ("parity.sph", PARITY),
        ("deep/odd.sph", ODD),
        ("family.sph", FAMILY),
    ])
}

/// The messages of a tree that must be refused.
fn refusal(t: &Tree) -> String {
    t.plan().expect_err("the tree is refused").to_string()
}

fn on_every_backend(f: impl Fn(&dyn Fn(&Plan) -> Outcome)) {
    fn one<B: Backend>(open: impl FnOnce() -> B, f: &impl Fn(&dyn Fn(&Plan) -> Outcome)) {
        let store = Store::new(open());
        f(&|p| Outcome {
            result: p.write(&store).map_err(|e| e.to_string()),
            names: names(&store),
            records: store.read(|tx| tx.record_count()).unwrap(),
            seq: store.last_seq().unwrap(),
            members: members(&store),
        });
    }
    let d = tempfile::tempdir().unwrap();
    let d = d.path();
    one(
        || sophia_store::sqlite::Sqlite::open(d.join("s")).unwrap(),
        &f,
    );
    one(
        || sophia_store::redb_store::Redb::open(d.join("r")).unwrap(),
        &f,
    );
    one(
        || sophia_store::lmdb_store::Lmdb::open(d.join("l")).unwrap(),
        &f,
    );
    one(
        || sophia_store::duckdb_store::DuckDb::open(d.join("d")).unwrap(),
        &f,
    );
}

/// What a store holds after a build.
struct Outcome {
    result: Result<sophia_build::Report, String>,
    names: BTreeMap<String, String>,
    records: u64,
    seq: u64,
    members: BTreeMap<String, usize>,
}

fn names<B: Backend>(s: &Store<B>) -> BTreeMap<String, String> {
    let all = s.read(|tx| tx.names_under("", usize::MAX)).unwrap();
    all.into_iter()
        .map(|n| (n.path, n.target.digest().to_hex()))
        .collect()
}

fn members<B: Backend>(s: &Store<B>) -> BTreeMap<String, usize> {
    let ids = s.read(|tx| tx.nominal_ids()).unwrap();
    ids.iter()
        .map(|id| (s.nominal(id).unwrap().unwrap(), s.methods(id).unwrap()))
        .filter(|(_, m)| !m.is_empty())
        .map(|(n, m)| (n.label, m.len()))
        .collect()
}

fn hex(p: &Plan) -> BTreeMap<String, String> {
    let ids = p.ids().into_iter();
    ids.map(|(n, d)| (n, d.to_hex())).collect()
}

#[test]
fn every_backend_holds_the_ids_the_files_give() {
    let plan = all().plan().unwrap();
    let again = all().plan().unwrap();
    assert_eq!(plan, again);
    assert_eq!(plan.ids().len(), 7);
    on_every_backend(|write| {
        let first = write(&plan);
        let report = first.result.unwrap();
        assert_eq!(report.store.added.len(), 7);
        assert_eq!(first.names, hex(&plan));
        // A signature each, and the two rules.
        let two = [("family.ancestor".into(), 3), ("family.parent".into(), 1)];
        assert_eq!(first.members, BTreeMap::from(two));
        // The same files again: nothing is logged.
        let second = write(&plan);
        assert_eq!(second.result.unwrap().store, Default::default());
        assert_eq!(second.seq, first.seq);
    });
}

#[test]
fn a_rebuild_leaves_what_a_fresh_build_holds() {
    let first = all().plan().unwrap();
    let mut t = all();
    t.files.remove("deep/odd.sph");
    t.files.insert(
        "parity.sph".into(),
        "namespace std.parity\nfunction even(n::nat.Nat)::Bool\n    true\nend\n".into(),
    );
    let family = FAMILY.replace("rule ancestor_base", "rule base");
    let family = family.replace("relation parent", "relation begot");
    let family = family.replace("parent(X", "begot(X");
    t.files.insert("family.sph".into(), family);
    let second = t.plan().unwrap();
    on_every_backend(|write| {
        write(&first).result.unwrap();
        let rebuilt = write(&second);
        let report = rebuilt.result.unwrap().store;
        let removed = ["family.ancestor_base", "family.parent", "std.parity.odd"];
        assert_eq!(report.removed, removed);
        assert_eq!(report.added, ["family.base", "family.begot"]);
        let changed: Vec<&str> = report.changed.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(changed, ["family.ancestor_step", "std.parity.even"]);
        on_every_backend_fresh(&second, &rebuilt.names, rebuilt.records, &rebuilt.members);
        // And back again.
        let back = write(&first);
        assert_eq!(back.names, hex(&first));
        on_every_backend_fresh(&first, &back.names, back.records, &back.members);
    });
}

/// Compares a rebuilt store's content with a fresh build in memory.
fn on_every_backend_fresh(
    plan: &Plan,
    expected: &BTreeMap<String, String>,
    records: u64,
    of: &BTreeMap<String, usize>,
) {
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    plan.write(&store).unwrap();
    assert_eq!(&names(&store), expected);
    assert_eq!(store.read(|tx| tx.record_count()).unwrap(), records);
    assert_eq!(&members(&store), of);
}

#[test]
fn recursion_across_files_is_recursion_in_one() {
    let across = all().plan().unwrap().ids();
    let one = NAT.to_string()
        + PARITY.trim_start().split_once('\n').unwrap().1
        + ODD.split_once('\n').unwrap().1;
    // One text of the editor's kind, where all names are short.
    let text = one
        .replace("# The numbers.\nnamespace std.nat\n", "")
        .replace("nat.Nat", "Nat");
    let (items, warnings) = parse_text(&EmptyEnv, "", &text, Limits::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let defs: Vec<Definition> = items.iter().map(|i| i.definition().clone()).collect();
    let records = normalise_batch(&defs, &mut Default::default()).unwrap();
    for (name, r) in ["std.nat.Nat", "std.parity.even", "std.parity.odd"]
        .iter()
        .zip(&records)
    {
        assert_eq!(across[*name], r.id, "{name}");
    }
    assert_eq!(records[1].component_size, 2);
}

#[test]
fn faults_name_their_place() {
    let with = |path: &str, text: &str| {
        let mut t = all();
        t.files.insert(path.into(), text.into());
        refusal(&t)
    };
    // Twice, in two files.
    let e = with(
        "x.sph",
        "namespace std.nat\n\ndata Nat :: Type\n    a :: Nat\nend\n",
    );
    assert_eq!(
        e,
        "x.sph:3:6: `std.nat.Nat` is defined twice (first at nat.sph:4:6)"
    );
    // Not resolved. Every fault is listed, not only the first.
    let e = with(
        "x.sph",
        "namespace x\nconst a::Int64 = missing\nconst b::Int64 = std.gone(1)\n",
    );
    assert_eq!(
        e,
        "x.sph:2:18: `missing` is not defined\nx.sph:3:18: `std.gone` is not defined"
    );
    // Ids.
    let id = "0".repeat(64);
    for text in [format!("#{id}"), format!("##{id}"), "@member(0)".into()] {
        let e = with("x.sph", &format!("namespace x\nconst a::Int64 = {text}\n"));
        assert_eq!(e, "x.sph:2:18: a source file holds names, not ids");
    }
    // No namespace, and more than one.
    let e = with("x.sph", "const a::Int64 = 1\n");
    assert!(e.starts_with("x.sph:1:1: a source file starts with `namespace`"));
    let e = with("x.sph", "namespace a b\n");
    assert!(
        e.starts_with("x.sph:1:13: expected the end of the line"),
        "{e}"
    );
    // A primitive the configuration does not declare.
    let e = with("x.sph", "namespace x\nconst f::Any = @prim(launch)\n");
    assert!(e.starts_with("x.sph:2:7: `x.f` uses the primitive `launch`"));
    let ok = tree(&[("x.sph", "namespace x\nconst f::Any = @prim(add_int)\n")]);
    ok.plan().unwrap();
    // Syntax.
    let e = with("x.sph", "namespace x\nconst f::Any = (\n");
    assert!(e.starts_with("x.sph:3:1: "), "{e}");
}

#[test]
fn a_configuration_this_program_does_not_implement_is_refused() {
    let with = |from: &str, to: &str| {
        assert!(CONFIG.contains(from), "{from}");
        let mut t = all();
        t.config = CONFIG.replacen(from, to, 1);
        let e = t.plan().unwrap_err();
        assert!(matches!(e, BuildError::Config(_)));
        e.to_string()
    };
    for (from, to, entry) in [
        ("format = 1", "format = 2", "`format`"),
        ("growing", "frozen", "B-122"),
        ("growing", "ripe", "`stage`"),
        ("core@1", "core@2", "`identity.normaliser`"),
        ("\"Any\", ", "", "`Any`"),
        ("\"Any\"", "\"Any\", \"Int128\"", "`Int128`"),
        ("\"map\"", "\"map\", \"filter\"", "`filter`"),
        ("--> Int64\" }", "--> Int99\" }", "`identity.prims.add_int`"),
        (
            "--> Int64\" }",
            "--> Int64\\nconst b::Int64 = 1\" }",
            "add_int",
        ),
        (
            "Int64 --> Int64 --> Int64\" }",
            "Int64 --> Int64\" }",
            "its type is",
        ),
        (
            "Int64\" }",
            "Int64\", add_things = \"Int64\" }",
            "no primitive `add_things`",
        ),
        ("\"function\"", "\"proc\"", "`syntax.function`"),
        ("\"end\"", "\"braces\"", "`syntax.blocks`"),
        ("\"+\" = \"sum\"", "\"+\" = \"product\"", "`+`"),
        ("\"+\" = \"sum\"", "", "`+`"),
        ("\"+\" = \"sum\"", "\"+\" = \"sum\"\n\"%\" = \"sum\"", "`%`"),
        ("[syntax]", "[syntax]\ncolour = 1", "colour"),
        (
            "[syntax]",
            "[checks]\ntypes = \"simpel\"\n[syntax]",
            "`checks.types`",
        ),
        (
            "[syntax]",
            "[checks]\ntype = \"simple\"\n[syntax]",
            "`type`",
        ),
    ] {
        let e = with(from, to);
        assert!(e.starts_with("sophialang.toml: "), "{e}");
        assert!(e.contains(entry), "{to}: {e}");
    }
    let mut c = Config::current();
    c.identity.prims = Config::parse(CONFIG).unwrap().identity.prims;
    assert_eq!(Config::parse(CONFIG).unwrap(), c);
}

#[test]
fn a_captured_name_is_reported() {
    let user = "namespace a.b\nconst user::Int64 = f(1)\nconst size::Any = length\n";
    let outer = "namespace a\nfunction f(x::Int64)::Int64\n    x\nend\n";
    let inner = "namespace a.b\nfunction f(x::Int64)::Int64\n    2\nend\nconst length::Int64 = 1\n";
    let before = tree(&[("u.sph", user), ("o.sph", outer)]).plan().unwrap();
    let after = tree(&[("u.sph", user), ("o.sph", outer), ("i.sph", inner)]);
    let after = after.plan().unwrap();
    let said = |p: &Plan, s: &Store<_>| -> Vec<String> {
        let r = p.write(s).unwrap();
        let line =
            |c: sophia_build::Captured| format!("{} {}: {} -> {}", c.name, c.path, c.was, c.now);
        r.captured.into_iter().map(line).collect()
    };
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    assert!(said(&before, &store).is_empty());
    assert_eq!(
        said(&after, &store),
        [
            "a.b.size length: the built-in length -> a.b.length",
            "a.b.user f: a.f -> a.b.f"
        ]
    );
    // The inner one goes again: the outer one is meant.
    assert_eq!(said(&before, &store).len(), 2);
    // A changed target, and a reference written anew, are no captures.
    let changed = tree(&[
        ("u.sph", &user.replace("f(1)", "g(1)")),
        (
            "o.sph",
            &(outer.replace("    x\n", "    3\n") + "function g(x::Int64)::Int64\n    1\nend\n"),
        ),
        (
            "i.sph",
            "namespace a.b\nfunction g(x::Int64)::Int64\n    1\nend\n",
        ),
    ]);
    assert!(said(&changed.plan().unwrap(), &store).is_empty());
}

#[test]
fn a_store_with_a_life_of_its_own_is_refused() {
    let plan = all().plan().unwrap();
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    store.new_nominal("sophialang", "relation", "mine").unwrap();
    let before = store.last_seq().unwrap();
    assert!(matches!(
        plan.write(&store),
        Err(BuildError::Store(StoreError::NotFromSources))
    ));
    assert_eq!(store.last_seq().unwrap(), before);
    // A derived folder store without names yet is someone else's too.
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    store.set_derived().unwrap();
    assert!(plan.write(&store).is_err());
}

#[test]
fn a_built_store_shows_text_and_refuses_edits() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("s");
    let store = Store::new(sophia_store::sqlite::Sqlite::open(&file).unwrap());
    all().plan().unwrap().write(&store).unwrap();
    drop(store);
    let i = Interface::open(sophia_store::sqlite::Sqlite::open(&file).unwrap(), "t").unwrap();
    let key = Key::name("std.parity.even");
    let (text, token) = i.fetch_text(&key).unwrap();
    assert!(text.contains("odd(k)"), "{text}");
    let edit = i.write_text(&key, token, &text.replace("true", "false"));
    assert!(
        matches!(edit, Err(EditError::Store(_) | EditError::Refused(_))),
        "{edit:?}"
    );
}

/// B-041: a built store holds exactly the comments of its files.
#[test]
fn comments_are_those_of_the_files() {
    let commented = |text: &str| {
        let mut t = all();
        t.files.insert(
            "parity.sph".into(),
            PARITY.replace(
                "namespace std.parity\n",
                &format!("# the file's\nnamespace std.parity\n{text}"),
            ),
        );
        t.plan().unwrap()
    };
    let (none, one, other) = (
        commented(""),
        commented("# first\n"),
        commented("# second\n"),
    );
    on_every_backend(|write| {
        write(&none).result.unwrap();
        let first = write(&one);
        first.result.unwrap();
        // The same files again: nothing is logged.
        assert_eq!(write(&one).seq, first.seq);
        write(&other).result.unwrap();
        write(&none).result.unwrap();
    });
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("s");
    for (plan, expected) in [
        (&one, Some("# first")),
        (&other, Some("# second")),
        (&none, None),
    ] {
        let store = Store::new(sophia_store::sqlite::Sqlite::open(&file).unwrap());
        plan.write(&store).unwrap();
        // The namespaces' sets (`std.parity` and `std.nat`) and the one of `even`.
        let sets = store.read(|tx| tx.annotation_ids()).unwrap().len();
        assert_eq!(sets, 2 + usize::from(expected.is_some()));
        drop(store);
        let i = Interface::open(sophia_store::sqlite::Sqlite::open(&file).unwrap(), "t").unwrap();
        let (text, _) = i.fetch_text(&Key::name("std.parity.even")).unwrap();
        match expected {
            // `even` prints after `odd`, its group's first member.
            Some(line) => assert!(text.contains(&format!("{line}\nfunction even")), "{text}"),
            None => assert!(!text.contains('#'), "{text}"),
        }
        assert!(!text.contains("the file's"), "{text}");
    }
}

/// B-132: a file generated from a built store holds the comments its files
/// held above `namespace` and after the last definition.
#[test]
fn a_built_store_holds_the_comments_of_its_files() {
    let odd = format!("# Odd numbers.\n{}\n# done with odd\n", ODD.trim_start());
    let nat = format!("{NAT}\n# More to come.\n");
    let export = |files: &[(&str, &str)]| {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("s");
        let store = Store::new(sophia_store::sqlite::Sqlite::open(&file).unwrap());
        tree(files).plan().unwrap().write(&store).unwrap();
        drop(store);
        let i = Interface::open(sophia_store::sqlite::Sqlite::open(&file).unwrap(), "t").unwrap();
        i.export("std.nat").unwrap().text
    };
    let text = export(&[("nat.sph", &nat), ("parity.sph", PARITY), ("odd.sph", &odd)]);
    assert!(text.starts_with("# The numbers.\n#! "), "{text}");
    assert!(text.ends_with("\n# More to come.\n"), "{text}");

    // Two files of one namespace: each distinct block once, whatever the
    // files are called.
    let other = "# Another part.\nnamespace std.nat\n# More to come.\n";
    let two = |a, b| {
        export(&[
            (a, nat.as_str()),
            (b, other),
            ("c.sph", "namespace std.nat\n"),
        ])
    };
    let text = two("a.sph", "b.sph");
    assert_eq!(text, two("z.sph", "b.sph"));
    assert_eq!(text.matches("More to come").count(), 1, "{text}");
    assert!(
        text.starts_with("# Another part.\n#\n# The numbers.\n#! "),
        "{text}"
    );
}

/// A namespace that vanishes from the files leaves no comments behind.
#[test]
fn a_vanished_namespace_keeps_no_comments() {
    let mut with = all();
    with.files.insert(
        "gone.sph".into(),
        "# Head.\nnamespace gone\nconst one::Int64 = 1\n# Tail.\n".into(),
    );
    let (with, without) = (with.plan().unwrap(), all().plan().unwrap());
    fn check<B: Backend>(open: B, with: &Plan, without: &Plan) {
        let store = Store::new(open);
        with.write(&store).unwrap();
        let tail = store.namespace_comments("gone").unwrap().tail;
        assert_eq!(tail, [" Tail."]);
        without.write(&store).unwrap();
        assert_eq!(
            store.namespace_comments("gone").unwrap(),
            Default::default()
        );
        // Only the set of `std.nat` is left: nothing of `gone` is kept.
        assert_eq!(store.read(|tx| tx.annotation_ids()).unwrap().len(), 1);
    }
    let d = tempfile::tempdir().unwrap();
    let d = d.path();
    let sqlite = sophia_store::sqlite::Sqlite::open(d.join("s")).unwrap();
    check(sqlite, &with, &without);
    let redb = sophia_store::redb_store::Redb::open(d.join("r")).unwrap();
    check(redb, &with, &without);
    let lmdb = sophia_store::lmdb_store::Lmdb::open(d.join("l")).unwrap();
    check(lmdb, &with, &without);
    let duckdb = sophia_store::duckdb_store::DuckDb::open(d.join("d")).unwrap();
    check(duckdb, &with, &without);
}

#[test]
fn a_remark_in_a_file_is_reported() {
    let mut t = all();
    t.files.insert(
        "parity.sph".into(),
        PARITY.replace("function even", "#! mine\nfunction even"),
    );
    let plan = t.plan().unwrap();
    assert_eq!(plan.remarks.len(), 1, "{:?}", plan.remarks);
    assert_eq!(plan.remarks[0].file, "parity.sph");
}

#[test]
fn folders_are_read_and_links_out_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("lang");
    std::fs::create_dir_all(root.join("deep/.git")).unwrap();
    let put = |p: &str, t: &str| std::fs::write(root.join(p), t).unwrap();
    assert!(
        matches!(Tree::read(&root), Err(BuildError::Io { .. })),
        "no configuration"
    );
    put("sophialang.toml", CONFIG);
    for (p, t) in &all().files {
        put(p, t);
    }
    put("deep/.git/no.sph", "not read");
    put("notes.md", "not read");
    assert_eq!(Tree::read(&root).unwrap(), all());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(root.join("nat.sph"), root.join("again.sph")).unwrap();
        assert_eq!(Tree::read(&root).unwrap(), all(), "read once, where it is");
        std::fs::write(d.path().join("out.sph"), NAT).unwrap();
        symlink(d.path().join("out.sph"), root.join("out.sph")).unwrap();
        let e = Tree::read(&root).unwrap_err().to_string();
        assert!(e.contains("leads outside"), "{e}");
        std::fs::remove_file(root.join("out.sph")).unwrap();
    }
    std::fs::write(root.join("bad.sph"), [0xff, 0xfe]).unwrap();
    assert!(Tree::read(&root).unwrap_err().to_string().contains("UTF-8"));
    put("bad.sph", &" ".repeat(600 * 1024));
    assert!(
        Tree::read(&root)
            .unwrap_err()
            .to_string()
            .contains("larger")
    );
}

/// Definitions of one namespace each: `kind` picks the form, `to` whom it
/// refers to (by position), so cycles and chains both occur.
fn generated(shape: &[(u8, usize)]) -> Vec<(String, String)> {
    let ns = |k: usize| format!("t.n{}", k % 3);
    shape
        .iter()
        .enumerate()
        .map(|(k, (kind, to))| {
            let to = to % shape.len();
            // A path as a person would write it: relative to `t`.
            let target = format!("n{}.d{to}", to % 3);
            let text = match kind % 4 {
                0 => format!("function d{k}(x::Int64)::Int64\n    {target}(x + {k})\nend\n"),
                1 => format!("const d{k}::Any = {target}\n"),
                2 => format!("relation d{k} :: Int64 --> Prop\n"),
                _ => format!("rule d{k}(X) = {target}(X) :- {target}(X)\n"),
            };
            (ns(k), text)
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]
    /// Files mean nothing: any way to spread the same definitions over files,
    /// in any order, gives the same ids and the same records.
    #[test]
    fn files_and_order_mean_nothing(
        shape in prop::collection::vec((any::<u8>(), any::<usize>()), 1..12),
        keys in prop::collection::vec((any::<u32>(), 0usize..4), 12),
    ) {
        let defs = generated(&shape);
        let spread = |place: &dyn Fn(usize) -> (u32, usize)| {
            let mut order: Vec<usize> = (0..defs.len()).collect();
            order.sort_by_key(|k| place(*k).0);
            let mut files: BTreeMap<String, String> = BTreeMap::new();
            for k in order {
                let (ns, text) = &defs[k];
                let name = format!("{}/{ns}.sph", place(k).1);
                files
                    .entry(name)
                    .or_insert_with(|| format!("namespace {ns}\n"))
                    .push_str(text);
            }
            Tree { config: CONFIG.into(), files }.plan().unwrap()
        };
        let a = spread(&|k| (k as u32, 0));
        let b = spread(&|k| keys[k]);
        prop_assert_eq!(a.ids(), b.ids());
        let ids = |p: &Plan| {
            let mut v: Vec<_> = p.build.records.iter().map(|r| r.id).collect();
            v.sort();
            v
        };
        prop_assert_eq!(ids(&a), ids(&b));
        let members = |p: &Plan| -> Vec<Vec<_>> {
            p.build.relations.iter().map(|r| {
                let mut v: Vec<_> = r.members.iter().map(|m| p.build.records[*m].id).collect();
                v.sort();
                v
            }).collect()
        };
        prop_assert_eq!(members(&a), members(&b));
    }
}

#[test]
fn ill_formed_definitions_are_refused_and_named() {
    let with = |text: &str| {
        let mut t = all();
        t.files
            .insert("x.sph".into(), format!("namespace x\n{text}"));
        refusal(&t)
    };
    // Erased in the signature, used by the body.
    let e = with("function f({A::Type}, x::Int64)::Bool\n    A == x\nend\n");
    assert_eq!(
        e,
        "x.sph:3:5: `x.f`: `A` is erased (usage 0), and is used where a value is computed"
    );
    // Every fault of every definition, by its place.
    let e = with(
        "const a::Any = std.nat.Nat.succ(1, 2)
const b::Int64 = std.parity.even(std.nat.Nat.zero, 1)
",
    );
    assert_eq!(
        e,
        "x.sph:2:16: `x.a`: `succ` gets 2 arguments, and takes 1
x.sph:3:18: `x.b`: `std.parity.even` gets 2 arguments, and takes 1"
    );
    // A struct has the fields of its layout.
    let e = with("struct P\n    a::Int64\nend\nconst p::P = P(1, 2)\n");
    assert_eq!(e, "x.sph:5:14: `x.p`: `x.P` gets 2 arguments, and takes 1");
}

/// B-130b: a fault points at what is wrong, at any depth, and at the name
/// only when nothing of it is written.
#[test]
fn a_fault_points_at_what_is_wrong() {
    let with = |text: &str| {
        let mut t = all();
        t.files
            .insert("x.sph".into(), format!("namespace x\n{text}"));
        refusal(&t)
    };
    let at = |e: &str| e.split(": ").next().unwrap().to_string();
    // The call inside a body, after a `let`.
    let e = with(
        "function f(n::Int64)::Int64\n    let y = n + 1\n    y + std.nat.Nat.succ(1, 2)\n    end\nend\n",
    );
    assert_eq!(at(&e), "x.sph:4:9", "{e}");
    // A case of a match, at its body.
    let e = with(
        "function g(n::std.nat.Nat)::Int64\n    match n :: std.nat.Nat\n        zero => 0\n        succ(a, b) => 1\n    end\nend\n",
    );
    assert_eq!(at(&e), "x.sph:5:23", "{e}");
    // Far down: each level of the term is one call.
    let deep = |n: usize| {
        format!(
            "const d::Any = {}std.nat.Nat.succ(1, 2){}\n",
            "std.nat.Nat.succ(".repeat(n),
            ")".repeat(n)
        )
    };
    let e = with(&deep(2000));
    let column = "const d::Any = ".len() + 2000 * "std.nat.Nat.succ(".len() + 1;
    assert_eq!(at(&e), format!("x.sph:2:{column}"), "{}", at(&e));
    // In a type, and in a field of a struct.
    let e = with("const t::std.nat.Nat.succ(1, 2) = 1\n");
    assert_eq!(at(&e), "x.sph:2:10", "{e}");
    let e = with("struct S\n    a::Int64\n    b::std.nat.Nat.succ(1, 2)\nend\n");
    assert_eq!(at(&e), "x.sph:4:8", "{e}");
}

/// The type checker runs where the configuration asks for it (B-130).
#[test]
fn types_are_checked_on_request() {
    let with = |checks: &str, text: &str| {
        let mut t = all();
        t.config += checks;
        t.files
            .insert("x.sph".into(), format!("namespace x\n{text}"));
        t
    };
    let simple = "\n[checks]\ntypes = \"simple\"\n";
    let bad = "struct P\n    a::Int64\nend\nconst p::P = P(true)\nconst q::Int64 = @prim(add_int)(1, p)\n";
    assert_eq!(
        refusal(&with(simple, bad)),
        "x.sph:5:16: `x.p`: `true` has type `Bool`, where `Int64` is expected
x.sph:6:36: `x.q`: `x.p` has type `x.P`, where `Int64` is expected"
    );
    let ids = with("", bad).plan().unwrap().ids();
    assert!(ids.contains_key("x.p"));

    let good = "struct P
    a::Int64
end
const p::P = P(3)
function a_of(p::P)::Int64
    match p :: P
        P(a) => a
    end
end
const q::Int64 = @prim(add_int)(1, a_of(p))
struct Unit
end
const u::Unit = Unit()
const ty::Type = Unit
relation near :: P --> P --> Prop
rule far(X, Y, Z) = near(X, Z) :- near(X, Y), near(Y, Z)
const n::Int64 = length(\"ab\")
";
    let (typed, plain) = (with(simple, good).plan().unwrap(), with("", good).plan());
    let plain = plain.unwrap();
    // The checker changes no id.
    assert_eq!(typed.ids(), plain.ids());
    assert_eq!(plain.undecided, []);
    let open: Vec<String> = typed.undecided.iter().map(|e| e.to_string()).collect();
    assert_eq!(
        open,
        ["x.sph:18:18: `x.n`: `length` needs dispatch (B-131)"]
    );
}

/// `generic` and `method` from files (B-123): the methods are the members
/// of the generic function, from whichever file, and have no names.
#[test]
fn methods_join_their_generic_function() {
    let shapes = "namespace geo
struct Circle
    r::Float64
end
# Any surface.
generic area
# Of a circle.
method area(c::Circle)::Float64
    match c :: Circle
        Circle(r) => r * r
    end
end
";
    let more = "namespace geo
method area(n::Int64)::Int64
    n
end
function total(c::Circle)::Float64
    area(c)
end
";
    let t = tree(&[("shapes.sph", shapes), ("more.sph", more)]);
    let plan = t.plan().unwrap_or_else(|e| panic!("{e}"));
    let ids = plan.ids();
    let names: Vec<&str> = ids.keys().map(String::as_str).collect();
    assert_eq!(names, ["geo.Circle", "geo.area", "geo.total"]);

    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Sqlite::open(d.path().join("s")).unwrap());
    let report = plan.write(&store).unwrap();
    assert_eq!(report.store.members_changed, 3, "a layout and two methods");
    let area = Interface::open(Sqlite::open(d.path().join("s")).unwrap(), "r").unwrap();
    let (text, _) = area.fetch_text(&Key::name("geo.area")).unwrap();
    for part in [
        "# Any surface.\ngeneric area",
        "# Of a circle.\nmethod area(c::Circle)",
        "method area(n::Int64)",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // The files again, without one method.
    let fewer = tree(&[("shapes.sph", shapes), ("more.sph", "namespace geo\n")]);
    let report = fewer.plan().unwrap().write(&store).unwrap();
    assert_eq!(report.store.members_changed, 1);

    let dup = "namespace geo\nmethod area(x::Circle)::Float64\n    1.0\nend\n";
    let e = refusal(&tree(&[("shapes.sph", shapes), ("dup.sph", dup)]));
    assert!(
        e.contains("`geo.area` has a method with these parameter types already, at "),
        "{e}"
    );
    let stray = "namespace geo\nmethod nothing(x::Int64)::Int64\n    x\nend\n";
    assert_eq!(
        refusal(&tree(&[("x.sph", stray)])),
        "x.sph:2:8: `nothing` is not a generic function"
    );
    let both = "namespace geo\ngeneric f\nfunction f(x::Int64)::Int64\n    x\nend\n";
    assert!(refusal(&tree(&[("x.sph", both)])).contains("`geo.f` is defined twice"));
}

/// `@index` is for the one type it was made for (B-042).
#[test]
fn an_index_needs_the_pinned_type() {
    let std = include_str!("../../../lang/std/index.sph");
    let user = "namespace x\nconst first::std.index.Index = @index(1)\n";
    let with = |index: &str| {
        let mut files = vec![("x.sph", user)];
        if !index.is_empty() {
            files.push(("index.sph", index));
        }
        tree(&files)
    };
    assert!(with(std).plan().is_ok());
    assert_eq!(
        refusal(&with("")),
        "x.sph:2:32: `@index` needs `std.index.Index`, which these files do not define"
    );
    let other = "namespace std.index\ndata Index :: Type\n    offset :: UInt64 --> Index\nend\n";
    assert_eq!(
        refusal(&with(other)),
        "x.sph:2:7: `x.first`: `@index` needs the `std.index.Index` it was made for, and these files define another"
    );
    // A position counts from 1 in a file, whoever reads it (SPEC-012).
    let mut zero = with(std);
    zero.files
        .insert("x.sph".into(), user.replace("@index(1)", "@index(0)"));
    assert_eq!(
        refusal(&zero),
        "x.sph:2:32: `@index(0)` is no position: they count from 1 to 9223372036854775807"
    );
}

/// A store may hold what an older version, or another writer, let in.
#[test]
fn an_ill_formed_definition_in_a_store_is_reported_and_read() {
    let int = || sophialang_core::Term::Nominal(sophialang_core::samples::builtin("Int64"));
    let bad = Definition::constant(int(), sophialang_core::Term::Var(4));
    let record = normalise_batch(std::slice::from_ref(&bad), &mut Default::default())
        .unwrap()
        .remove(0);
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    all().plan().unwrap().write(&store).unwrap();
    assert_eq!(sophia_build::check_store(&store).unwrap(), []);
    store.put_records(std::slice::from_ref(&record)).unwrap();
    let found = sophia_build::check_store(&store).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, record.id);
    assert_eq!(found[0].faults, ["nothing binds the variable 4"]);
    let back = store.read(|tx| tx.record(&record.id)).unwrap().unwrap();
    assert_eq!(sophialang_core::definition_of(&back).unwrap(), bad);
}

#[test]
fn a_struct_is_nominal_and_its_layout_its_member() {
    let shapes = |fields: &str| {
        let text = format!(
            "namespace geo\nstruct Circle\n{fields}end\nstruct Disc\n    r::Float64\nend\nfunction same(c::Circle)::Circle\n    c\nend\n"
        );
        let mut t = all();
        t.files.insert("geo.sph".into(), text);
        t.plan().unwrap()
    };
    let (one, two) = (
        shapes("    r::Float64\n"),
        shapes("    r::Float64\n    s::Int64\n"),
    );
    // Two structs of one layout are two types; new fields keep the id.
    assert_ne!(one.ids()["geo.Circle"], one.ids()["geo.Disc"]);
    for name in ["geo.Circle", "geo.Disc", "geo.same"] {
        assert_eq!(one.ids()[name], two.ids()[name], "{name}");
    }
    on_every_backend(|write| {
        let first = write(&one);
        first.result.unwrap();
        assert_eq!(first.members["geo.Circle"], 1);
        assert_eq!(first.members["geo.Disc"], 1);
        let second = write(&two);
        let report = second.result.unwrap().store;
        assert!(report.changed.is_empty(), "{:?}", report.changed);
        assert_eq!(report.members_changed, 2);
        assert_eq!(second.members["geo.Circle"], 1);
    });
    let mut t = all();
    t.files.insert(
        "geo.sph".into(),
        "namespace geo\nstruct P\n    a::Int64\n    a::Bool\nend\n".into(),
    );
    assert!(refusal(&t).contains("two fields named `a`"));
}

/// A struct keeps its id when its fields change, so the result of a test that
/// uses one holds for that layout only.
#[test]
fn a_result_holds_for_the_layouts_it_used() {
    let text = "namespace t
struct Point
    x::Int64
    y::Int64
end
function first(p::Point)::Int64
    match p :: Point
        Point(a, _) => a
    end
end
test one = first(Point(1, 2)) == 1
test two = 1 + 1 == 2
";
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    let run = |text: &str| {
        let plan = tree(&[("t.sph", text)]).plan().unwrap();
        plan.write(&store).unwrap();
        let r = sophia_build::test_store(&store, Default::default(), None)
            .unwrap()
            .results;
        r.into_iter()
            .map(|t| (t.kept, t.problem))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(text), [(false, None), (false, None)]);
    assert_eq!(run(text), [(true, None), (true, None)]);
    // Another layout under the same id, and the very same test.
    let other = text.replace("    y::Int64\n", "    z::Int64\n");
    assert_eq!(run(&other), [(false, None), (true, None)]);
    assert_eq!(run(&other), [(true, None), (true, None)]);
}

/// SR-54: a test runs again only when something it reaches has changed.
#[test]
fn results_are_kept_until_the_test_changes() {
    use sophialang_eval::Limits;
    let text = "namespace t
function twice(x::Int64)::Int64
    x + x
end
function thrice(x::Int64)::Int64
    x + twice(x)
end
test one = 1 + 1 == 2
test two = twice(2) == 4
test three = thrice(2) == 7
test open = ?(Int64) == 1
test later = length(\"a\") == 1
";
    let plan = |text: &str| tree(&[("t.sph", text)]).plan().unwrap();
    let store = Store::new(sophia_store::sqlite::Sqlite::open_in_memory().unwrap());
    // The names of the tests that ran, and those that did not pass.
    let run = |limits: Limits| {
        let r = sophia_build::test_store(&store, limits, None)
            .unwrap()
            .results;
        assert_eq!(r.len(), 5);
        let names = |f: &dyn Fn(&sophia_build::TestResult) -> bool| {
            let found = r.iter().filter(|t| f(t)).map(|t| t.name[2..].to_string());
            found.collect::<Vec<_>>().join(" ")
        };
        (names(&|t| !t.kept), names(&|t| t.problem.is_some()), r)
    };
    let all = Limits::default();
    plan(text).write(&store).unwrap();
    let (ran, failed, first) = run(all);
    assert_eq!(ran, "later one open three two");
    assert_eq!(failed, "later open three");
    let seq = store.last_seq().unwrap();
    // What the interpreter cannot do yet is not kept.
    let (ran, failed, again) = run(all);
    assert_eq!((&ran[..], &failed[..]), ("later", "later open three"));
    assert_eq!(store.last_seq().unwrap(), seq);
    for (a, b) in first.iter().zip(&again) {
        assert_eq!((&a.name, &a.problem), (&b.name, &b.problem));
    }
    let three = again.iter().find(|t| t.name == "t.three").unwrap();
    assert_eq!(three.problem.as_deref(), Some("it is false, for 6 and 7"));
    // An unrelated definition, and another name for a parameter.
    let more = text.replace(
        "(x::Int64)::Int64\n    x + x",
        "(n::Int64)::Int64\n    n + n",
    );
    plan(&format!("{more}const new::Int64 = 1\n"))
        .write(&store)
        .unwrap();
    assert_eq!(run(all).0, "later");
    // A change to `thrice`, then one to `twice`.
    let thrice = text.replace("x + twice(x)", "1 + (x + twice(x))");
    plan(&thrice).write(&store).unwrap();
    let (ran, failed, _) = run(all);
    assert_eq!((&ran[..], &failed[..]), ("later three", "later open"));
    let twice = thrice.replace("    x + x", "    2 * x");
    plan(&twice).write(&store).unwrap();
    assert_eq!(run(all).0, "later three two");
    // The old text again: its results are still known.
    plan(text).write(&store).unwrap();
    assert_eq!(run(all).0, "later");
    // Other limits are another question.
    let few = Limits { steps: 5, ..all };
    assert_eq!(run(few).0, "later one open three two");
    // `later` too is kept: five steps end before `length` is reached.
    assert_eq!(run(few).0, "");
    assert_eq!(run(all).0, "later");
}

#[test]
fn a_call_that_no_method_takes_is_listed() {
    let text = "namespace geo
generic area
method area(n::Int64)::Int64
    n
end
function total(n::Int64)::Int64
    area(n, n)
end
function fine(n::Int64)::Int64
    area(n)
end
";
    let plan = tree(&[("a.sph", text)]).plan().unwrap();
    assert_eq!(
        plan.unmatched,
        ["`geo.total` calls `geo.area` with 2 arguments, which no method of it takes"]
    );
}

/// A method can ask for a matrix of one element type; `size` can have methods;
/// the calls that a matrix takes are not listed as without a method.
#[test]
fn matrices_from_files() {
    let index = include_str!("../../../lang/std/index.sph");
    let text = "namespace m
const a::Matrix(Float64) = reshape([1.0, 2.0, 3.0, 4.0], 2, 2)
const b::Matrix(Int64) = reshape(Int64[], 0, 0)
generic kind
method kind(x::Matrix(Float64))::Int64
    1
end
method kind(x::Matrix(Int64))::Int64
    2
end
method kind(x::Vector(Float64))::Int64
    3
end
struct Wide
    of::Matrix(Float64)
end
method size(w::Wide, d::Int64)::Int64
    match w :: Wide
        Wide(m) => 10 * size(m, d)
    end
end
test floats = kind(a) == 1
test empty_ints = kind(b) == 2
test vector = kind([1.0]) == 3
test own_size = size(Wide(a), 2) == 20
test reads = a[@index(1), @index(2)] == 3.0
";
    let plan = tree(&[("index.sph", index), ("m.sph", text)])
        .plan()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(plan.unmatched.is_empty(), "{:?}", plan.unmatched);
    let tests = plan.run_tests(Default::default());
    assert_eq!(tests.iter().filter(|t| t.name.starts_with("m.")).count(), 5);
    for t in tests {
        assert_eq!(t.problem, None, "{}", t.name);
    }
    let odd = format!("{text}const odd::Any = reshape([1.0], 1)\nconst one::Any = size(a)\n");
    let plan = tree(&[("index.sph", index), ("m.sph", &odd)])
        .plan()
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(plan.unmatched.len(), 2, "{:?}", plan.unmatched);

    // The type checker names the index that is wrong, here the second.
    let wrong = "namespace m\nfunction f(m::Matrix(Float64))::Float64\n    m[@index(1), 2]\nend\n";
    let mut t = tree(&[("index.sph", index), ("m.sph", wrong)]);
    t.config = include_str!("../../../lang/sophialang.toml").into();
    let e = refusal(&t);
    assert!(e.contains("m.sph:3:18") && e.contains("`Int64`"), "{e}");
}

/// Vectors from files, with the type checker on (Array Values): they run, the
/// checker changes no id and knows what it can, and a wrong one is refused.
#[test]
fn vectors_from_files() {
    let with = |text: &str| {
        let index = include_str!("../../../lang/std/index.sph");
        let text = format!("namespace v\n{text}");
        let mut t = tree(&[("index.sph", index), ("v.sph", &text)]);
        t.config = include_str!("../../../lang/sophialang.toml").into();
        t
    };
    let good = "const xs::Vector(Float64) = [1.0, 2.0, 3.0]
const ys::Vector(Float64) = Float64[]
function at(v::Vector(Float64), i::std.index.Index)::Float64
    v[i]
end
const two::Float64 = at(xs, std.index.Index.offset(1))
const n::Int64 = length(xs)
test reads = two == 2.0
test counts = n == 3
test none = length(ys) == 0
test same = xs == [1.0, 2.0, 3.0]
";
    let plan = with(good).plan().unwrap_or_else(|e| panic!("{e}"));
    // `std.index` calls methods of `+` and `-`, which the checker leaves open.
    let open: Vec<_> = plan
        .undecided
        .iter()
        .filter(|e| e.file != "index.sph")
        .collect();
    assert!(open.is_empty(), "{open:?}");
    assert!(plan.unmatched.is_empty(), "{:?}", plan.unmatched);
    for t in plan.run_tests(Default::default()) {
        assert_eq!(t.problem, None, "{}", t.name);
    }
    let bad = "const xs::Vector(Float64) = [1, 2]
const x::Float64 = [1.0][1]
const b::Bool = length(xs)
";
    let e = refusal(&with(bad));
    assert!(
        e.contains("v.sph:2:") && e.contains("v.sph:3:") && e.contains("v.sph:4:"),
        "{e}"
    );
}
