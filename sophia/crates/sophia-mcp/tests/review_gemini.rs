//! Issue 40 (G-BUG-22): the agent server's startup, listing and query
//! detection. See `sophia_mcp.md`.

use std::path::{Path, PathBuf};
use std::process::Command;

use sophia_interface::Interface;
use sophia_mcp::{Config, SophiaServer};
use sophia_store::sqlite::Sqlite;

const SERVER: &str = env!("CARGO_BIN_EXE_sophia-mcp");
const WORKER: &str = env!("CARGO_BIN_EXE_sophia-mcp-worker");

fn sample(dir: &Path) -> PathBuf {
    let path = dir.join("store.sqlite");
    let i = Interface::open(Sqlite::open(&path).unwrap(), "test").unwrap();
    i.load_sample().unwrap();
    path
}

#[test]
fn help_goes_to_stdout_and_exits_zero() {
    for flag in ["-h", "--help"] {
        let out = Command::new(SERVER).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{flag}: {out:?}");
        assert!(out.stdout.starts_with(b"usage: sophia-mcp"), "{out:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_missing_or_unexecutable_worker_is_refused_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let store = sample(dir.path());
    let plain = dir.path().join("plain-file");
    std::fs::write(&plain, "not a program").unwrap();
    for worker in [dir.path().join("no-such-worker"), plain] {
        let e = SophiaServer::open(Config::new(&store, &worker))
            .err()
            .unwrap_or_else(|| panic!("{} accepted", worker.display()));
        assert!(e.contains("worker"), "{e}");
    }
}

#[test]
fn a_full_list_without_the_settings_is_not_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let store = sample(dir.path());
    let all = SophiaServer::open(Config::new(&store, WORKER))
        .unwrap()
        .list_namespace("")
        .unwrap();
    let mut config = Config::new(&store, WORKER);
    config.max_nodes = all["children"].as_array().unwrap().len();
    let capped = SophiaServer::open(config)
        .unwrap()
        .list_namespace("")
        .unwrap();
    assert_eq!(capped, all);
    assert_eq!(capped["truncated"], false, "{capped}");
}

#[test]
fn a_query_may_break_the_line_after_its_keyword() {
    let dir = tempfile::tempdir().unwrap();
    let store = sample(dir.path());
    let mut config = Config::new(&store, WORKER);
    config.allow_edits = true;
    let server = SophiaServer::open(config).unwrap();
    for (name, text) in [
        ("lines", "query\nlines()\n select p where name(p, _)\nend"),
        ("tabs", "select\tp where name(p, _)"),
        ("noted", "# a note\nselect\np where name(p, _)"),
    ] {
        let saved = server.add_text("q", name, text, true);
        assert!(saved.is_ok(), "{name}: {saved:?}");
    }
}
