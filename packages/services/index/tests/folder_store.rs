#![cfg(all(feature = "sophia", not(target_arch = "wasm32")))]
use moonkale_core::{NodeId, Query, Source, SourceTruth, TextPatch, Transaction, Value, Version};
use moonkale_index::{
    folder_store::{CodeFile, FolderStore, STORE_PATH},
    IndexSource,
};
use moonkale_project_fs::FolderSource;
use moonkale_sources_sophia::SophiaSource;
use sophia_store::{sqlite::Sqlite, LogOp, Store, Target};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::Arc,
};

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir_all(p.join("src")).unwrap();
    fs::create_dir_all(p.join("pkg")).unwrap();
    fs::write(
        p.join("Cargo.toml"),
        "[package]\nname = \"demo-crate\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        p.join("src/lib.rs"),
        "pub fn add(x: i32) -> i32 { x + 1 }\n",
    )
    .unwrap();
    fs::write(p.join("pkg/__init__.py"), "").unwrap();
    fs::write(p.join("pkg/a.py"), "def double(x):\n    return x * 2\n").unwrap();
    fs::write(
        p.join("P.jl"),
        "module P\ninclude(\"a.jl\")\ninclude(\"b.jl\")\nend\n",
    )
    .unwrap();
    fs::write(
        p.join("a.jl"),
        "const answer = 1\nf(x::Int) = x\nf(x::Float64) = x\ncaller(x) = f(x)\n",
    )
    .unwrap();
    fs::write(p.join("b.jl"), "const other = 2\n").unwrap();
    fs::write(p.join(".gitignore"), "ignored.py\n").unwrap();
    fs::write(p.join("ignored.py"), "SECRET = 'do not store'\n").unwrap();
    fs::write(p.join(".env"), "SECRET=do-not-store\n").unwrap();
    fs::write(p.join("config.toml"), "secret = 'do not store'\n").unwrap();
    fs::write(p.join("large.py"), " ".repeat(512 * 1024 + 1)).unwrap();
    dir
}
async fn open(dir: &tempfile::TempDir) -> (Arc<FolderSource>, IndexSource) {
    let folder = Arc::new(FolderSource::open(dir.path()).unwrap());
    let index = IndexSource::build(folder.clone()).await.unwrap();
    (folder, index)
}
fn store(dir: &tempfile::TempDir) -> Store<Sqlite> {
    Store::new(Sqlite::open(dir.path().join(STORE_PATH)).unwrap())
}
fn manifests(s: &Store<Sqlite>) -> BTreeMap<String, sophia_store::FileManifest> {
    s.files()
        .unwrap()
        .into_iter()
        .map(|p| {
            let m = s.file_manifest(&p).unwrap().unwrap();
            (p, m)
        })
        .collect()
}
fn content_names(s: &Store<Sqlite>) -> BTreeMap<String, sophia_hash::Digest> {
    s.read(|tx| {
        Ok(tx
            .names_under("", 1000)?
            .into_iter()
            .filter_map(|n| match n.target {
                Target::Content(id) => Some((n.path, id)),
                _ => None,
            })
            .collect())
    })
    .unwrap()
}

#[tokio::test]
async fn reopen_is_a_measured_noop_and_only_eligible_code_enters_store() {
    let dir = fixture();
    let (_, first) = open(&dir).await;
    let r = first.folder_store_report().unwrap();
    assert_eq!(r.written.files, 6);
    assert_eq!(r.parsed_files, 6);
    let s = store(&dir);
    let before = manifests(&s);
    let seq = s.last_seq().unwrap();
    let names = s.read(|tx| tx.names_under("", 1000)).unwrap();
    assert!(names.iter().any(|n| n.path == "rs.demo_crate.add"));
    assert!(names.iter().any(|n| n.path == "py.pkg.a.double"));
    assert!(names.iter().any(|n| n.path == "jl.P.answer"));
    assert!(!before["a.jl"].facts.is_empty(), "generic call fact");
    assert!(before.keys().all(|p| !p.contains("ignored")
        && !p.starts_with('.')
        && !p.ends_with("toml")
        && p != "large.py"));
    let (_, second) = open(&dir).await;
    let r = second.folder_store_report().unwrap();
    assert_eq!(
        (r.parsed_files, r.written.files, r.skipped_files),
        (0, 0, 6)
    );
    assert_eq!(manifests(&s), before);
    assert_eq!(s.last_seq().unwrap(), seq);
    assert_eq!(
        fs::read_to_string(dir.path().join(".moonkale/.gitignore")).unwrap(),
        "*\n"
    );
}

#[tokio::test]
async fn one_file_change_rewrites_only_that_manifest_and_definition_id_matches_index() {
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    let s = store(&dir);
    let before = manifests(&s);
    fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn add(x: i32) -> i32 { x + 2 }\n",
    )
    .unwrap();
    index
        .refresh_batch(&[NodeId::derive(&folder.id(), "src/lib.rs")])
        .await
        .unwrap();
    assert_eq!(index.folder_store_report().unwrap().written.files, 1);
    let after = manifests(&s);
    let diff: Vec<_> = before.keys().filter(|p| before[*p] != after[*p]).collect();
    assert_eq!(diff, vec!["src/lib.rs"]);
    let all = index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    let def = all
        .nodes
        .iter()
        .find(|n| n.label.contains("add") && n.kind.is_definition())
        .unwrap();
    let id = index.content_id(def.id).await.unwrap();
    let target = s.resolve("rs.demo_crate.add").unwrap().unwrap().target;
    let Target::Nominal(generic) = target else {
        panic!("function group")
    };
    let members = s.read(|tx| tx.relation(&generic)).unwrap();
    assert_eq!(members[0].member.as_bytes(), &id.digest);
}

#[tokio::test]
async fn debounce_move_is_one_batch_and_feed_reports_move_without_delete_create() {
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    let s = store(&dir);
    let seq = s.last_seq().unwrap();
    fs::write(
        dir.path().join("a.jl"),
        "f(x::Int) = x\nf(x::Float64) = x\ncaller(x) = f(x)\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("b.jl"),
        "const other = 2\nconst answer = 3\n",
    )
    .unwrap();
    index
        .refresh_batch(&[
            NodeId::derive(&folder.id(), "a.jl"),
            NodeId::derive(&folder.id(), "b.jl"),
        ])
        .await
        .unwrap();
    assert_eq!(index.folder_store_report().unwrap().written.files, 2);
    let feed = s.read(|tx| tx.log_since(seq, 1000)).unwrap();
    let ops: Vec<_> = feed
        .iter()
        .filter(|e| e.subject == "jl.P.answer")
        .map(|e| e.op)
        .collect();
    assert_eq!(ops, vec![LogOp::MoveName]);
    let source = SophiaSource::open(dir.path().join(STORE_PATH))
        .await
        .unwrap();
    let all = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    let name = all
        .nodes
        .iter()
        .find(|n| n.native_key == "name:jl.P.answer")
        .unwrap();
    assert_eq!(
        source.fetch_text(name.id).await.unwrap().0,
        "const answer = 3"
    );
}

async fn inputs(folder: &FolderSource) -> Vec<CodeFile> {
    let (entries, _) =
        moonkale_index::walk::walk(folder, folder.descriptor().root, &Default::default())
            .await
            .unwrap();
    let mut files = Vec::new();
    for (_, node) in entries {
        if moonkale_index::walk::wants_text(&node, &Default::default())
            && matches!(node.language_hint(), Some("rust" | "julia" | "python"))
        {
            let (text, _) = folder.fetch_text(node.id).await.unwrap();
            files.push(CodeFile { node, text });
        }
    }
    files
}
#[tokio::test]
async fn name_claimed_adds_owner_and_retries_once() {
    let dir = fixture();
    let (folder, _) = open(&dir).await;
    fs::write(dir.path().join("a.jl"), "").unwrap();
    fs::write(dir.path().join("b.jl"), "const answer = 8\n").unwrap();
    let files = inputs(&folder).await;
    let writer = FolderStore::open(dir.path()).unwrap();
    let r = writer
        .sync_selected(&files, Some(&BTreeSet::from(["b.jl".to_string()])))
        .unwrap();
    assert_eq!(r.retries, 1);
    assert_eq!(r.written.files, 2);
    let s = store(&dir);
    assert!(s.file_manifest("a.jl").unwrap().unwrap().names.is_empty());
    assert!(s.resolve("jl.P.answer").unwrap().is_some());
}

#[tokio::test]
async fn deleting_cache_and_normaliser_mismatch_rebuild_content_names_and_ids() {
    let dir = fixture();
    let (_, first) = open(&dir).await;
    let names = content_names(&store(&dir));
    drop(first);
    fs::remove_file(dir.path().join(STORE_PATH)).unwrap();
    let (_, second) = open(&dir).await;
    assert_eq!(content_names(&store(&dir)), names);
    store(&dir)
        .set_meta("folder/normaliser", b"moonkale-wp66@0")
        .unwrap();
    let (_, third) = open(&dir).await;
    assert!(third.folder_store_report().unwrap().rebuilt);
    assert_eq!(content_names(&store(&dir)), names);
    assert_eq!(third.folder_store_report().unwrap().written.files, 6);
    drop(second);
}

#[tokio::test]
async fn derived_source_refuses_writes_and_falls_back_to_current_file_with_stale_marker() {
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    let source = SophiaSource::open(dir.path().join(STORE_PATH))
        .await
        .unwrap();
    assert_eq!(source.descriptor().truth, SourceTruth::Files);
    assert!(!source.descriptor().capabilities.write);
    let all = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    let name = all
        .nodes
        .iter()
        .find(|n| n.native_key == "name:jl.P.answer")
        .unwrap();
    assert_eq!(
        source.fetch_text(name.id).await.unwrap().0,
        "const answer = 1"
    );
    let fresh = "# changed before watcher\nconst answer = 99\n";
    fs::write(dir.path().join("a.jl"), fresh).unwrap();
    assert_eq!(source.fetch_text(name.id).await.unwrap().0, fresh);
    assert_eq!(source.stale_files(), vec!["a.jl"]);
    assert_eq!(
        source.query(Query::Node(name.id)).await.unwrap().nodes[0].props["stale"],
        Value::Bool(true)
    );
    assert!(source
        .apply(Transaction::write_text(
            name.id,
            Version(0),
            TextPatch::whole("bad", 1)
        ))
        .await
        .is_err());
    index
        .refresh(NodeId::derive(&folder.id(), "a.jl"))
        .await
        .unwrap();
    assert_eq!(
        source.fetch_text(name.id).await.unwrap().0,
        "const answer = 99"
    );
    assert!(source.stale_files().is_empty());
    // A live reader must follow recreation, rather than hold the deleted DB.
    fs::remove_file(dir.path().join(STORE_PATH)).unwrap();
    index
        .refresh_batch(&[folder.descriptor().root])
        .await
        .unwrap();
    let all = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert!(all.nodes.iter().any(|n| n.native_key == "name:jl.P.answer"));
}

#[tokio::test]
async fn julia_dependency_change_rewrites_unchanged_caller_and_retracts_generic_facts() {
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    // Move the caller into the other included file, keeping the module.
    fs::write(
        dir.path().join("a.jl"),
        "f(x::Int) = x\nf(x::Float64) = x\n",
    )
    .unwrap();
    fs::write(dir.path().join("b.jl"), "caller(x) = f(x)\n").unwrap();
    index
        .refresh_batch(&[folder.descriptor().root])
        .await
        .unwrap();
    let s = store(&dir);
    let before = s.file_manifest("b.jl").unwrap().unwrap();
    assert_eq!(before.facts.len(), 1);
    let subject = before.spans[0].0;
    let source = SophiaSource::open(dir.path().join(STORE_PATH))
        .await
        .unwrap();
    let all = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert!(all
        .edges
        .iter()
        .any(|e| e.kind == moonkale_core::EdgeKind::Calls));
    // With one method, f becomes an ordinary content reference. The caller
    // bytes are unchanged, but its identity and file-owned fact must change.
    fs::write(dir.path().join("a.jl"), "f(x::Int) = x\n").unwrap();
    index
        .refresh(NodeId::derive(&folder.id(), "a.jl"))
        .await
        .unwrap();
    let after = s.file_manifest("b.jl").unwrap().unwrap();
    assert_eq!(before.source, after.source);
    assert_ne!(before.spans, after.spans);
    assert!(after.facts.is_empty());
    assert!(s.read(|tx| tx.facts_of(&subject)).unwrap().is_empty());
}

#[tokio::test]
async fn duplicate_claim_rolls_back_and_is_reported_without_an_unbounded_retry() {
    // Two sibling crates with one package name claim the same names: a real
    // collision. (`lib.rs` beside `main.rs` in one crate is not one: main is
    // its own target, under `bin::<package>`.)
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    fs::create_dir_all(dir.path().join("crate_a/src")).unwrap();
    fs::write(
        dir.path().join("crate_a/Cargo.toml"),
        "[package]\nname = \"dup\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("crate_a/src/lib.rs"),
        "pub const COLLISION: i32 = 1;\n",
    )
    .unwrap();
    index
        .refresh(NodeId::derive(&folder.id(), "crate_a/src/lib.rs"))
        .await
        .unwrap();
    let s = store(&dir);
    let before = manifests(&s);
    let seq = s.last_seq().unwrap();
    fs::create_dir_all(dir.path().join("crate_b/src")).unwrap();
    fs::write(
        dir.path().join("crate_b/Cargo.toml"),
        "[package]\nname = \"dup\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("crate_b/src/lib.rs"),
        "pub const COLLISION: i32 = 2;\n",
    )
    .unwrap();
    index
        .refresh(NodeId::derive(&folder.id(), "crate_b/src/lib.rs"))
        .await
        .unwrap();
    assert!(index.folder_store_report().is_err());
    assert_eq!(s.last_seq().unwrap(), seq);
    assert_eq!(manifests(&s), before);
}

#[cfg(unix)]
#[test]
fn cache_paths_cannot_follow_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    symlink(outside.path(), dir.path().join(".moonkale")).unwrap();
    assert!(FolderStore::open(dir.path()).is_err());
    fs::remove_file(dir.path().join(".moonkale")).unwrap();
    fs::create_dir(dir.path().join(".moonkale")).unwrap();
    symlink(
        outside.path().join("untouched"),
        dir.path().join(STORE_PATH),
    )
    .unwrap();
    assert!(FolderStore::open(dir.path()).is_err());
    assert!(!outside.path().join("untouched").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn code_symlink_to_hidden_secret_is_not_persisted() {
    let dir = fixture();
    std::os::unix::fs::symlink(".env", dir.path().join("alias.py")).unwrap();
    let (_, index) = open(&dir).await;
    assert!(index.folder_store_report().is_ok());
    assert!(!store(&dir).files().unwrap().iter().any(|p| p == "alias.py"));
}

fn cache_query(memory: bool) -> Query {
    Query::Text {
        dialect: "code-graph".into(),
        text: serde_json::to_string(&(
            memory,
            Query::All {
                limit: 1000,
                kinds: None,
            },
        ))
        .unwrap(),
    }
}
fn report_text(result: moonkale_core::QueryResult) -> String {
    result.table.unwrap().rows[0][0].to_string()
}
#[tokio::test]
async fn graph_reads_cache_and_setting_forces_index_search_stays_indexed() {
    let dir = fixture();
    let (_, index) = open(&dir).await;
    let reader: Arc<dyn Source> = Arc::new(
        SophiaSource::open(index.folder_store_path().unwrap())
            .await
            .unwrap(),
    );
    let expected = reader
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    index.set_cache_reader(Ok(reader));
    let cached = index.query(cache_query(false)).await.unwrap();
    assert!(expected
        .nodes
        .iter()
        .all(|node| cached.nodes.contains(node)));
    assert!(cached
        .nodes
        .iter()
        .filter(|n| n.kind.is_definition())
        .all(|n| n.source.as_str().starts_with("sophia:")));
    let memory = index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert_eq!(index.query(cache_query(true)).await.unwrap(), memory);
    assert_ne!(expected, memory);
    assert!(index
        .query(Query::Text {
            dialect: "search".into(),
            text: "answer".into()
        })
        .await
        .unwrap()
        .table
        .is_some());
    index.set_cache_reader(Err(moonkale_core::SourceError::Io(
        "injected open failure".into(),
    )));
    assert_eq!(index.query(cache_query(false)).await.unwrap(), memory);
    assert!(!report_text(
        index
            .query(Query::Text {
                dialect: "code-graph-status".into(),
                text: String::new()
            })
            .await
            .unwrap()
    )
    .is_empty());
}

#[tokio::test]
async fn cache_directory_failure_preserves_folder_index() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.py"), "def answer():\n    return 42\n").unwrap();
    fs::write(dir.path().join(".moonkale"), "directory open failure").unwrap();
    let (_, index) = open(&dir).await;
    assert!(index.folder_store_report().is_err());
    let memory = index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert!(!memory.nodes.is_empty());
    assert_eq!(index.query(cache_query(false)).await.unwrap(), memory);
}

#[tokio::test]
async fn broken_database_rebuilds_once_and_authored_store_is_protected() {
    let dir = fixture();
    fs::create_dir(dir.path().join(".moonkale")).unwrap();
    fs::write(dir.path().join(STORE_PATH), "broken sqlite").unwrap();
    let (_, index) = open(&dir).await;
    assert!(index.folder_store_report().unwrap().rebuilt);
    assert!(!store(&dir).files().unwrap().is_empty());
    drop(index);
    let dir = fixture();
    fs::create_dir(dir.path().join(".moonkale")).unwrap();
    let authored = Store::new(Sqlite::open(dir.path().join(STORE_PATH)).unwrap());
    authored.set_meta("authored-test", b"keep").unwrap();
    let (_, index) = open(&dir).await;
    assert!(index.folder_store_report().is_err());
    assert_eq!(
        authored.meta("authored-test").unwrap(),
        Some(b"keep".to_vec())
    );
}

#[tokio::test]
async fn check_cache_same_then_detects_one_corrupt_record_in_copy_and_repairs() {
    use sophia_store::Backend;
    let dir = fixture();
    let (_, index) = open(&dir).await;
    let check = || Query::Text {
        dialect: "check-code-cache".into(),
        text: String::new(),
    };
    assert_eq!(report_text(index.query(check()).await.unwrap()), "same");
    // Corrupt a disposable copy, never the source fixture's original store.
    let copy = fixture();
    fs::create_dir(copy.path().join(".moonkale")).unwrap();
    fs::copy(dir.path().join(STORE_PATH), copy.path().join(STORE_PATH)).unwrap();
    {
        let backend = Sqlite::open(copy.path().join(STORE_PATH)).unwrap();
        let id = backend
            .read(|tx| Ok(tx.records_of_kind(None, 1)?[0]))
            .unwrap();
        let mut record = backend.read(|tx| tx.record(&id)).unwrap().unwrap();
        record.bytes.push(0);
        backend
            .write(|tx| {
                tx.remove_record(&id)?;
                tx.put_record(&record)
            })
            .unwrap();
    }
    let (_, copied_index) = open(&copy).await;
    let message = report_text(copied_index.query(check()).await.unwrap());
    assert!(
        message.contains("cache problem; rebuilt: stale record:"),
        "{message}"
    );
    assert_eq!(
        report_text(copied_index.query(check()).await.unwrap()),
        "same"
    );
    assert_eq!(report_text(index.query(check()).await.unwrap()), "same");
}

#[tokio::test]
async fn local_code_file_reads_cache_but_notes_keep_their_index_neighbourhood() {
    let dir = fixture();
    fs::write(dir.path().join("Home.md"), "See [[Other]].").unwrap();
    let (folder, index) = open(&dir).await;
    let reader: Arc<dyn Source> = Arc::new(
        SophiaSource::open(index.folder_store_path().unwrap())
            .await
            .unwrap(),
    );
    index.set_cache_reader(Ok(reader));
    for (path, cache) in [("a.jl", true), ("Home.md", false)] {
        let query = Query::Neighbours {
            node: NodeId::derive(&folder.id(), path),
            depth: 2,
            direction: moonkale_core::Direction::Both,
        };
        let result = index
            .query(Query::Text {
                dialect: "code-graph".into(),
                text: serde_json::to_string(&(false, &query)).unwrap(),
            })
            .await
            .unwrap();
        assert!(!result.nodes.is_empty(), "{path}");
        if cache {
            assert!(result
                .nodes
                .iter()
                .all(|n| n.source.as_str().starts_with("sophia:")));
        } else {
            let mut expected = index.query(query).await.unwrap();
            let mut result = result;
            // Neighbourhood traversal order is deliberately unspecified.
            expected.nodes.sort_by_key(|n| n.id);
            result.nodes.sort_by_key(|n| n.id);
            expected.edges.sort_by_cached_key(|e| format!("{e:?}"));
            result.edges.sort_by_cached_key(|e| format!("{e:?}"));
            assert_eq!(result, expected);
        }
    }
}

#[tokio::test]
async fn cache_read_failure_switches_to_current_index_with_visible_reason() {
    let dir = fixture();
    let (_, index) = open(&dir).await;
    let path = index.folder_store_path().unwrap();
    let reader: Arc<dyn Source> = Arc::new(SophiaSource::open(&path).await.unwrap());
    index.set_cache_reader(Ok(reader));
    fs::remove_file(path).unwrap();
    let expected = index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert_eq!(index.query(cache_query(false)).await.unwrap(), expected);
    let status = index
        .query(Query::Text {
            dialect: "code-graph-status".into(),
            text: String::new(),
        })
        .await
        .unwrap();
    assert!(report_text(status).starts_with("cache read failed:"));
}

fn mark_store_truth(dir: &tempfile::TempDir) {
    fs::create_dir_all(dir.path().join(".moonkale")).unwrap();
    fs::write(
        dir.path().join(moonkale_project_fs::truth::MARKER_PATH),
        r#"{"truth":"store","since":"2026-10-27"}"#,
    )
    .unwrap();
}

#[tokio::test]
async fn store_truth_protects_unreadable_store_and_sidecars_from_every_repair_path() {
    let dir = fixture();
    mark_store_truth(&dir);
    let bytes = b"unreadable SQLite database: authored data must survive";
    fs::write(dir.path().join(STORE_PATH), bytes).unwrap();
    // SQLite sidecars must be protected along with the main file.
    for suffix in ["-wal", "-shm", "-journal"] {
        fs::write(
            format!("{}{suffix}", dir.path().join(STORE_PATH).display()),
            bytes,
        )
        .unwrap();
    }
    let (folder, index) = open(&dir).await;
    assert_eq!(folder.descriptor().truth, SourceTruth::Store);
    assert_eq!(index.descriptor().truth, SourceTruth::Store);
    assert!(index
        .folder_store_report()
        .unwrap_err()
        .contains("the store is authored; the folder cache does not write it"));
    assert!(index.folder_store_path().is_none());
    assert!(index
        .query(Query::Text {
            dialect: "check-code-cache".into(),
            text: String::new(),
        })
        .await
        .unwrap_err()
        .to_string()
        .contains("the store is authored; the folder cache does not write it"));
    let writer = FolderStore::open(dir.path()).unwrap();
    assert!(writer.rebuild(&[]).is_err());
    assert!(writer.sync(&[]).is_err());
    assert!(writer.check(&[]).is_err());
    let memory = index
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    assert!(!memory.nodes.is_empty());
    assert_eq!(index.query(cache_query(false)).await.unwrap(), memory);
    // Store truth refuses the plain folder writer. An outside file edit
    // still must not let watcher reconciliation touch the authored store.
    let file = folder
        .query(Query::Text {
            dialect: "path".into(),
            text: "a.jl".into(),
        })
        .await
        .unwrap()
        .nodes
        .remove(0);
    let (text, version) = folder.fetch_text(file.id).await.unwrap();
    let refused = folder
        .apply(Transaction::write_text(
            file.id,
            version,
            TextPatch::whole("const external_edit = 9\n", text.chars().count()),
        ))
        .await;
    assert!(matches!(
        refused,
        Err(moonkale_core::SourceError::Unsupported(_))
    ));
    fs::write(dir.path().join("a.jl"), "const external_edit = 9\n").unwrap();
    index.refresh(file.id).await.unwrap();
    for suffix in ["", "-wal", "-shm", "-journal"] {
        assert_eq!(
            fs::read(format!("{}{suffix}", dir.path().join(STORE_PATH).display())).unwrap(),
            bytes
        );
    }
    assert!(!dir.path().join(".moonkale/.gitignore").exists());
}

#[tokio::test]
async fn store_truth_stopgap_leaves_readable_and_missing_stores_untouched() {
    let dir = fixture();
    let (_, index) = open(&dir).await;
    assert!(index.folder_store_report().is_ok());
    // This also protects the normaliser-rebuild path on an already-open writer.
    store(&dir)
        .set_meta("folder/normaliser", b"old-normaliser")
        .unwrap();
    let writer = FolderStore::open(dir.path()).unwrap();
    mark_store_truth(&dir);
    let before = fs::read(dir.path().join(STORE_PATH)).unwrap();
    assert!(writer.sync(&[]).is_err());
    assert!(writer.rebuild(&[]).is_err());
    assert!(writer.check(&[]).is_err());
    let (_, reopened) = open(&dir).await;
    assert!(reopened.folder_store_report().is_err());
    assert_eq!(fs::read(dir.path().join(STORE_PATH)).unwrap(), before);

    let missing = fixture();
    mark_store_truth(&missing);
    let (_, index) = open(&missing).await;
    assert!(index.folder_store_report().is_err());
    let protected = FolderStore::open(missing.path()).unwrap();
    fs::remove_file(missing.path().join(moonkale_project_fs::truth::MARKER_PATH)).unwrap();
    assert!(protected.sync(&[]).is_err());
    assert!(protected.rebuild(&[]).is_err());
    assert!(!missing.path().join(STORE_PATH).exists());
    assert!(!missing.path().join(".moonkale/.gitignore").exists());
}

#[tokio::test]
async fn cache_selection_resolves_to_index_and_refuses_shared_bodies() {
    let dir = fixture();
    let (_, index) = open(&dir).await;
    index.set_cache_reader(Ok(Arc::new(
        SophiaSource::open(index.folder_store_path().unwrap())
            .await
            .unwrap(),
    )));
    let visible = index.query(cache_query(false)).await.unwrap();
    let selected = visible
        .nodes
        .iter()
        .find(|n| n.kind.is_definition() && n.label == "add")
        .unwrap();
    let resolve = |node: &moonkale_core::Node| Query::Text {
        dialect: "index-node".into(),
        text: serde_json::to_string(node).unwrap(),
    };
    let mapped = index.query(resolve(selected)).await.unwrap();
    assert_eq!(mapped.nodes.len(), 1);
    assert_eq!(mapped.nodes[0].native_key, "src/lib.rs#fn:add");
    assert_ne!(mapped.nodes[0].id, selected.id);
    let mut native = selected.clone();
    native.native_key = mapped.nodes[0].native_key.clone();
    assert_eq!(
        index.query(resolve(&native)).await.unwrap().nodes,
        mapped.nodes
    );
    assert_eq!(
        index.query(resolve(&mapped.nodes[0])).await.unwrap().nodes,
        mapped.nodes
    );
    let mut foreign = selected.clone();
    foreign.source = moonkale_core::SourceId::new("sophia:other-folder");
    assert!(index
        .query(resolve(&foreign))
        .await
        .unwrap()
        .nodes
        .is_empty());

    fs::write(
        dir.path().join("copy.rs"),
        "pub fn copy(x: i32) -> i32 { x + 1 }\n",
    )
    .unwrap();
    let (_, index) = open(&dir).await;
    index.set_cache_reader(Ok(Arc::new(
        SophiaSource::open(index.folder_store_path().unwrap())
            .await
            .unwrap(),
    )));
    let selected = index
        .query(cache_query(false))
        .await
        .unwrap()
        .nodes
        .into_iter()
        .find(|n| n.kind.is_definition() && n.label == "add")
        .unwrap();
    assert!(index
        .query(resolve(&selected))
        .await
        .unwrap()
        .nodes
        .is_empty());
}

/// X-BUG-01 (2026-11-08): automorphic recursion (`f` and `g` identical up to
/// each other) used to be stored as a size-2 component with one record.
/// With normaliser 8 every stored component has exactly as many members as
/// its size, which Sophia's `Store::verify` and `collect` rely on. (Sophia's
/// own `Record::verify` re-hashes with its rules, which don't cover the
/// folder producer's digests; that is a separate question for Sophia.)
#[tokio::test]
async fn automorphic_recursion_is_stored_as_one_class() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::create_dir_all(p.join("src")).unwrap();
    fs::write(
        p.join("Cargo.toml"),
        "[package]\nname = \"demo-crate\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        p.join("src/lib.rs"),
        "pub fn f() -> i32 { g() }\npub fn g() -> i32 { f() }\n\
         pub fn odd(n: u32) -> bool { n != 0 && even(n - 1) }\n\
         pub fn even(n: u32) -> bool { n == 0 || odd(n - 1) }\n",
    )
    .unwrap();
    let (_folder, index) = open(&dir).await;
    let report = index.folder_store_report().unwrap();
    // f and g are one record; odd and even differ, so two more.
    assert_eq!(report.written.new_records, 3, "{report:?}");
    let s = store(&dir);
    let records = s.read(|tx| tx.records_of_kind(None, 1000)).unwrap();
    let mut sizes = Vec::new();
    for id in &records {
        let r = s.record(id).unwrap().unwrap();
        let members = s.read(|tx| tx.component(&r.component)).unwrap();
        assert_eq!(
            members.len() as u32,
            r.component_size,
            "record {} is one of {} stored members, not {}",
            id.to_hex(),
            members.len(),
            r.component_size
        );
        sizes.push(r.component_size);
        // Sophia v0.1.9: definitions carry Moonkale's normaliser, so Sophia
        // checks their component size only and calls them Foreign; its own
        // records (the manifest, the source text) rehash as Valid.
        let verified = s.verify(id).unwrap();
        assert!(verified.is_ok(), "{} verifies as {verified:?}", id.to_hex());
        if r.kind == "function_item" {
            assert!(
                matches!(verified, sophia_store::Verification::Foreign { .. }),
                "{verified:?}"
            );
        }
    }
    sizes.sort_unstable();
    // f and g are one size-1 class, odd and even a size-2 component, plus the
    // file's two non-recursive records. Before normaliser 8 the f/g record
    // claimed size 2 with one stored member and failed the check above.
    assert_eq!(sizes, [1, 1, 1, 2, 2]);
}

struct CountingSource {
    inner: Arc<FolderSource>,
    reads: std::sync::Mutex<Vec<NodeId>>,
}

#[moonkale_core::async_trait]
impl Source for CountingSource {
    fn id(&self) -> moonkale_core::SourceId {
        self.inner.id()
    }
    fn descriptor(&self) -> moonkale_core::SourceDescriptor {
        self.inner.descriptor()
    }
    async fn query(
        &self,
        query: Query,
    ) -> Result<moonkale_core::QueryResult, moonkale_core::SourceError> {
        self.inner.query(query).await
    }
    async fn fetch_text(
        &self,
        node: NodeId,
    ) -> Result<(String, Version), moonkale_core::SourceError> {
        self.reads.lock().unwrap().push(node);
        self.inner.fetch_text(node).await
    }
    async fn fetch_bytes(
        &self,
        node: NodeId,
    ) -> Result<(Vec<u8>, Version), moonkale_core::SourceError> {
        self.inner.fetch_bytes(node).await
    }
    async fn apply(
        &self,
        tx: Transaction,
    ) -> Result<moonkale_core::Applied, moonkale_core::SourceError> {
        self.inner.apply(tx).await
    }
}

#[tokio::test]
async fn refresh_reads_only_changed_file_updates_julia_module_deletes_and_equals_fresh_sync() {
    use moonkale_index::folder_store::digest::{differences, state};
    let dir = fixture();
    let folder = Arc::new(FolderSource::open(dir.path()).unwrap());
    let counting = Arc::new(CountingSource {
        inner: folder.clone(),
        reads: std::sync::Mutex::new(Vec::new()),
    });
    let index = IndexSource::build(counting.clone()).await.unwrap();
    counting.reads.lock().unwrap().clear();

    // 1. Edit one Rust file and refresh it; assert only that file was read from disk.
    let rs_id = NodeId::derive(&folder.id(), "src/lib.rs");
    fs::write(
        dir.path().join("src/lib.rs"),
        "pub fn add(x: i32) -> i32 { x + 10 }\n",
    )
    .unwrap();
    index.refresh(rs_id).await.unwrap();
    assert_eq!(*counting.reads.lock().unwrap(), vec![rs_id]);
    assert_eq!(index.folder_store_report().unwrap().written.files, 1);
    counting.reads.lock().unwrap().clear();

    // 2. Julia: editing one .jl file in a two-file module still produces correct records for both files.
    let s = store(&dir);
    let b_before = s.file_manifest("b.jl").unwrap().unwrap();
    fs::write(
        dir.path().join("b.jl"),
        "const other = 2\nuse_f(x) = f(x)\n",
    )
    .unwrap();
    let b_id = NodeId::derive(&folder.id(), "b.jl");
    index.refresh(b_id).await.unwrap();
    assert_eq!(*counting.reads.lock().unwrap(), vec![b_id]);
    counting.reads.lock().unwrap().clear();
    let b_mid = s.file_manifest("b.jl").unwrap().unwrap();
    assert_ne!(b_mid.source, b_before.source);
    assert!(!b_mid.facts.is_empty(), "b.jl calls generic f from a.jl");

    // Collapse f in a.jl to a single method; both a.jl and b.jl must be updated without re-reading b.jl.
    let a_id = NodeId::derive(&folder.id(), "a.jl");
    fs::write(
        dir.path().join("a.jl"),
        "const answer = 1\nf(x::Int) = x\ncaller(x) = f(x)\n",
    )
    .unwrap();
    index.refresh(a_id).await.unwrap();
    assert_eq!(*counting.reads.lock().unwrap(), vec![a_id]);
    counting.reads.lock().unwrap().clear();
    let a_after = s.file_manifest("a.jl").unwrap().unwrap();
    let b_after = s.file_manifest("b.jl").unwrap().unwrap();
    assert_eq!(a_after.generics[0].2.len(), 1);
    assert_eq!(b_after.source, b_mid.source);
    assert_ne!(b_after.spans, b_mid.spans);
    assert!(b_after.facts.is_empty());

    // 3. Deletion: deleting a file removes it from the store without reading any file.
    let py_id = NodeId::derive(&folder.id(), "pkg/a.py");
    fs::remove_file(dir.path().join("pkg/a.py")).unwrap();
    index.refresh(py_id).await.unwrap();
    assert!(counting.reads.lock().unwrap().is_empty());
    assert!(s.file_manifest("pkg/a.py").unwrap().is_none());
    assert!(s.resolve("py.pkg.a.double").unwrap().is_none());

    // 4. Equivalence: after these edits the store equals a fresh full sync.
    let actual = state(&s).unwrap();
    let fresh_dir = tempfile::tempdir().unwrap();
    for rel in [
        "Cargo.toml",
        "src/lib.rs",
        "pkg/__init__.py",
        "P.jl",
        "a.jl",
        "b.jl",
        ".gitignore",
        "ignored.py",
        ".env",
        "config.toml",
        "large.py",
    ] {
        let dst = fresh_dir.path().join(rel);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(dir.path().join(rel), dst).unwrap();
    }
    let fresh_folder = FolderSource::open(fresh_dir.path()).unwrap();
    let fresh_store = FolderStore::open(fresh_dir.path()).unwrap();
    fresh_store.sync(&inputs(&fresh_folder).await).unwrap();
    let expected = state(&store(&fresh_dir)).unwrap();
    assert_eq!(differences(&actual, &expected), Vec::<String>::new());
}

/// A file that was created and deleted before the index saw it (an editor's
/// temporary file) arrives as an unknown, derived id: refreshing it reads
/// nothing and rebuilds nothing.
#[tokio::test]
async fn refreshing_an_unknown_vanished_path_reads_nothing() {
    let dir = fixture();
    let folder = Arc::new(FolderSource::open(dir.path()).unwrap());
    let counting = Arc::new(CountingSource {
        inner: folder.clone(),
        reads: std::sync::Mutex::new(Vec::new()),
    });
    let index = IndexSource::build(counting.clone()).await.unwrap();
    let s = store(&dir);
    let seq = s.last_seq().unwrap();
    counting.reads.lock().unwrap().clear();
    index
        .refresh(NodeId::derive(&folder.id(), "src/4913"))
        .await
        .unwrap();
    assert!(counting.reads.lock().unwrap().is_empty());
    assert_eq!(s.last_seq().unwrap(), seq, "the store is untouched");
}

/// Review 2026-11-10, M-8: the version of a generic read from a derived
/// store was the XOR of its parts' file ids, so two methods in one file
/// cancelled to 0 whatever the file held.
#[tokio::test]
async fn a_generic_with_two_methods_in_one_file_has_a_version_that_follows_the_file() {
    let dir = fixture();
    let (folder, index) = open(&dir).await;
    let source = SophiaSource::open(dir.path().join(STORE_PATH))
        .await
        .unwrap();
    let all = source
        .query(Query::All {
            limit: 1000,
            kinds: None,
        })
        .await
        .unwrap();
    let f = all
        .nodes
        .iter()
        .find(|n| n.native_key == "name:jl.P.f")
        .unwrap()
        .id;
    let (text, before) = source.fetch_text(f).await.unwrap();
    assert!(
        text.contains("x::Int") && text.contains("x::Float64"),
        "{text}"
    );
    assert_ne!(before, Version(0));
    fs::write(
        dir.path().join("a.jl"),
        "const answer = 2\nf(x::Int) = x\nf(x::Float64) = x\ncaller(x) = f(x)\n",
    )
    .unwrap();
    index
        .refresh(NodeId::derive(&folder.id(), "a.jl"))
        .await
        .unwrap();
    let (_, after) = source.fetch_text(f).await.unwrap();
    assert_ne!(after, Version(0));
    assert_ne!(before, after);
}
