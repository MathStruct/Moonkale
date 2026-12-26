//! Issue 41 (G-BUG-23): the `sophia` command, run as a program. See
//! `main.md`.

use std::path::Path;
use std::process::{Command, Output};

use sophia_store::Store;
use sophia_store::sqlite::Sqlite;

fn sophia(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sophia"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let out = sophia(dir, args);
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn fails(dir: &Path, args: &[&str]) -> String {
    let out = sophia(dir, args);
    assert!(!out.status.success(), "{args:?} succeeded: {out:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn reading_a_missing_store_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    for backend in ["sqlite", "redb", "lmdb", "duckdb"] {
        for command in [
            &["ls"][..],
            &["verify"],
            &["stats"],
            &["log"],
            &["profile"],
            &["text", "a"],
            &["show", "a"],
            &["deps", "a"],
            &["sql", "select 1"],
            &["query", "select p where name(p, _)"],
            &["reconstruct", "a"],
            &["edit", "a", "file"],
        ] {
            let mut args = vec!["--store", "typo/store", "--backend", backend];
            args.extend(command);
            let err = fails(dir.path(), &args);
            assert!(err.contains("no store"), "{args:?}: {err}");
            assert!(!dir.path().join("typo").exists(), "{args:?} created it");
        }
    }
}

/// Every reading command still works on a store opened read-only.
#[test]
fn reading_commands_work_and_take_no_write_lock() {
    let dir = tempfile::tempdir().unwrap();
    for backend in ["sqlite", "redb", "lmdb", "duckdb"] {
        let at = ["--store", backend, "--backend", backend];
        let with = |c: &[&'static str]| [&at[..], c].concat();
        ok(dir.path(), &with(&["sample"]));
        for command in [
            &["ls"][..],
            &["verify"],
            &["stats"],
            &["log"],
            &["profile"],
            &["text", "sample.add"],
            &["show", "sample.add"],
            &["deps", "sample.add"],
            &["query", "select p where name(p, _)"],
        ] {
            ok(dir.path(), &with(command));
        }
        if backend == "sqlite" || backend == "duckdb" {
            ok(dir.path(), &with(&["sql", "select 1"]));
        }
    }
}

#[test]
fn a_flag_without_its_value_is_named() {
    let dir = tempfile::tempdir().unwrap();
    for flag in ["--store", "--backend"] {
        let err = fails(dir.path(), &[flag]);
        assert!(err.contains(&format!("{flag} needs a value")), "{err}");
    }
}

#[test]
fn query_text_may_start_with_a_comment_or_a_line_break() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["sample"]);
    for text in [
        "# names\nselect p where name(p, _)",
        "select\tp where name(p, _)",
        "query\nq()\n select p where name(p, _)\nend",
    ] {
        ok(dir.path(), &["query", text]);
    }
}

#[test]
fn save_takes_no_display_flag() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["sample"]);
    for flag in ["--explain", "--sql", "--plain"] {
        let q = "select p where name(p, _)";
        let err = fails(dir.path(), &["query", q, "--save", "q.all", flag]);
        assert!(err.contains("--save"), "{flag}: {err}");
    }
}

#[test]
fn a_short_id_finds_a_nominal_entity() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["--store", "s", "sample"]);
    let id = {
        let store = Store::new(Sqlite::open(dir.path().join("s")).unwrap());
        store
            .new_nominal("sophialang", "generic", "nameless")
            .unwrap()
    };
    for what in [id.to_hex()[..12].to_string(), id.to_hex()] {
        let out = ok(dir.path(), &["--store", "s", "show", &what]);
        assert!(out.starts_with("nominal generic"), "{out}");
    }
}

#[test]
fn add_names_a_query_after_itself_or_its_file() {
    let dir = tempfile::tempdir().unwrap();
    ok(dir.path(), &["sample"]);
    let add = |file: &str, text: &str| {
        std::fs::write(dir.path().join(file), text).unwrap();
        ok(dir.path(), &["add", "q", file])
    };
    let out = add(
        "a.q",
        "# every name\nquery named()\n select p where name(p, _)\nend",
    );
    assert!(out.starts_with("q.named -> "), "{out}");
    let out = add("every.name.q", "select p where name(p, _)");
    assert!(out.starts_with("q.every_name -> "), "{out}");
}
