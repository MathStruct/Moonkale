#![cfg(all(feature = "sophia", not(target_arch = "wasm32")))]
//! WP-21: the folder cache names a Rust file by its crate's module tree, which
//! follows `#[path]` attributes and custom `[lib]` and `[[bin]]` targets.
use moonkale_core::Source;
use moonkale_index::folder_store::{CodeFile, FolderStore, STORE_PATH};
use moonkale_project_fs::FolderSource;
use sophia_store::{sqlite::Sqlite, Store};
use std::{collections::BTreeSet, fs, path::Path};

fn write(root: &Path, rel: &str, text: &str) {
    let file = root.join(rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// The code files of a folder, as the index walk admits them.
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

/// Syncs the folder's cache from its files and returns the Rust names it holds.
async fn sync(dir: &tempfile::TempDir) -> BTreeSet<String> {
    let folder = FolderSource::open(dir.path()).unwrap();
    let files = inputs(&folder).await;
    FolderStore::open(dir.path()).unwrap().sync(&files).unwrap();
    let store = Store::new(Sqlite::open(dir.path().join(STORE_PATH)).unwrap());
    store
        .read(|tx| {
            Ok(tx
                .names_under("", 10_000)?
                .into_iter()
                .map(|n| n.path)
                .filter(|p| p.starts_with("rs."))
                .collect())
        })
        .unwrap()
}

fn expect(names: &BTreeSet<String>, want: &[&str]) {
    for w in want {
        assert!(names.contains(*w), "missing {w} in {names:#?}");
    }
}

fn custom_tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    write(
        p,
        "Cargo.toml",
        "[package]\nname = \"demo-crate\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"x\"\npath = \"tools/x.rs\"\n",
    );
    write(
        p,
        "src/lib.rs",
        "#[path = \"parts/odd.rs\"]\nmod renamed;\nmod outer {\n    #[path = \"other/x.rs\"]\n    mod inner;\n}\npub struct Top;\n",
    );
    write(p, "src/parts/odd.rs", "pub struct Odd;\n");
    write(p, "src/outer/other/x.rs", "pub struct Deep;\n");
    write(p, "tools/x.rs", "mod helper;\npub struct MainTop;\n");
    write(p, "tools/helper.rs", "pub struct HelperThing;\n");
    dir
}

#[tokio::test]
async fn path_attributes_and_custom_targets_name_their_files() {
    let dir = custom_tree();
    let names = sync(&dir).await;
    expect(
        &names,
        &[
            "rs.demo_crate.Top",
            "rs.demo_crate.renamed.Odd",
            "rs.demo_crate.outer.inner.Deep",
            "rs.demo_crate.bin.x.MainTop",
            "rs.demo_crate.bin.x.helper.HelperThing",
        ],
    );
    // The files' locations would have given these names instead.
    assert!(!names.contains("rs.demo_crate.parts.odd.Odd"), "{names:#?}");
    assert!(
        !names.contains("rs.demo_crate.tools.x.MainTop"),
        "{names:#?}"
    );
}

#[tokio::test]
async fn a_changed_manifest_renames_its_targets_on_the_next_sync() {
    let dir = custom_tree();
    sync(&dir).await;
    // Same text in every file: only the manifest moves the bin's module.
    write(
        dir.path(),
        "Cargo.toml",
        "[package]\nname = \"demo-crate\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"z\"\npath = \"tools/x.rs\"\n",
    );
    let names = sync(&dir).await;
    expect(
        &names,
        &[
            "rs.demo_crate.bin.z.MainTop",
            "rs.demo_crate.bin.z.helper.HelperThing",
        ],
    );
    assert!(!names.contains("rs.demo_crate.bin.x.MainTop"), "{names:#?}");
}

#[tokio::test]
async fn a_changed_mod_line_renames_the_file_it_named() {
    let dir = custom_tree();
    sync(&dir).await;
    // Remove the attribute: `renamed` is now the conventional `renamed.rs`,
    // which does not exist, so `parts/odd.rs` is named by its location.
    write(
        dir.path(),
        "src/lib.rs",
        "mod renamed;\nmod outer {\n    #[path = \"other/x.rs\"]\n    mod inner;\n}\npub struct Top;\n",
    );
    let names = sync(&dir).await;
    expect(&names, &["rs.demo_crate.parts.odd.Odd"]);
    assert!(!names.contains("rs.demo_crate.renamed.Odd"), "{names:#?}");
}

#[tokio::test]
async fn a_conventional_crate_keeps_its_names() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    write(
        p,
        "Cargo.toml",
        "[package]\nname = \"demo-crate\"\nversion = \"0.1.0\"\n",
    );
    write(p, "src/lib.rs", "mod a;\nmod b;\npub struct Top;\n");
    write(p, "src/a.rs", "pub struct A;\n");
    write(p, "src/b/mod.rs", "mod c;\n");
    write(p, "src/b/c.rs", "pub struct C;\n");
    write(p, "src/bin/tool.rs", "pub struct T;\n");
    let names = sync(&dir).await;
    expect(
        &names,
        &[
            "rs.demo_crate.Top",
            "rs.demo_crate.a.A",
            "rs.demo_crate.b.c.C",
            "rs.demo_crate.bin.tool.T",
        ],
    );
}
