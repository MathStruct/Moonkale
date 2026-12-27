#![cfg(all(feature = "sophia", not(target_arch = "wasm32")))]
//! WP-85: the folder cache links a Rust import through the crate's module tree
//! (`#[path]`, inline modules, custom targets, `main.rs` beside `lib.rs`), and
//! a change to a `mod` line moves the links of the files that import it.
use moonkale_core::{EdgeKind, Query, Source};
use moonkale_index::folder_store::{CodeFile, FolderStore, STORE_PATH};
use moonkale_project_fs::FolderSource;
use moonkale_sources_sophia::SophiaSource;
use std::{fs, path::Path};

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

/// Syncs the folder's cache from its files; returns the differences from a
/// fresh rebuild (empty when incremental and full agree).
async fn sync_and_check(dir: &Path) -> Vec<String> {
    let folder = FolderSource::open(dir).unwrap();
    let files = inputs(&folder).await;
    let store = FolderStore::open(dir).unwrap();
    store.sync(&files).unwrap();
    store.check(&files).unwrap()
}

/// The definitions that resolved calls in the cache reach, as (label, content
/// id) pairs, sorted and without repeats.
async fn resolved_targets(dir: &Path) -> Vec<(String, String)> {
    let cache = SophiaSource::open(&dir.join(STORE_PATH)).await.unwrap();
    let g = cache
        .query(Query::All {
            limit: 10_000,
            kinds: None,
        })
        .await
        .unwrap();
    let mut out: Vec<(String, String)> = g
        .edges
        .iter()
        .filter(|e| e.kind == EdgeKind::Calls && e.props.contains_key("resolved_via"))
        .filter_map(|e| {
            g.nodes
                .iter()
                .find(|n| n.id == e.to)
                .map(|n| (n.label.clone(), n.native_key.clone()))
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

async fn linked(dir: &tempfile::TempDir, files: &[(&str, &str)]) -> Vec<(String, String)> {
    for (rel, text) in files {
        write(dir.path(), rel, text);
    }
    assert!(sync_and_check(dir.path()).await.is_empty());
    resolved_targets(dir.path()).await
}

#[tokio::test]
async fn a_path_module_and_an_inline_nested_one_are_linked() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            (
                "src/lib.rs",
                "#[path = \"parts/odd.rs\"]\nmod renamed;\nuse crate::renamed::odd;\n\
                 mod outer {\n    #[path = \"other/x.rs\"]\n    mod inner;\n    \
                 use crate::outer::inner::deep;\n    pub fn caller() -> i32 { deep(1) }\n}\n\
                 pub fn caller() -> i32 { odd(1) }\n",
            ),
            ("src/parts/odd.rs", "pub fn odd(x: i32) -> i32 { x }\n"),
            (
                "src/outer/other/x.rs",
                "pub fn deep(x: i32) -> i32 { x * 3 }\n",
            ),
        ],
    )
    .await;
    assert_eq!(got.len(), 2, "two distinct definitions linked: {got:?}");
}

#[tokio::test]
async fn a_custom_binary_target_links_its_own_modules() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"x\"\npath = \"tools/x.rs\"\n",
            ),
            ("src/lib.rs", "pub fn nothing() {}\n"),
            (
                "tools/x.rs",
                "mod helper;\nuse crate::helper::help;\nfn main() { help(); }\n",
            ),
            ("tools/helper.rs", "pub fn help() {}\n"),
        ],
    )
    .await;
    assert_eq!(got.len(), 1, "{got:?}");
}

#[tokio::test]
async fn main_beside_lib_links_a_file_both_roots_agree_on_only() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"both\"\nversion = \"0.1.0\"\n",
            ),
            // Both roots declare `shared` and `other`: its import links.
            ("src/lib.rs", "mod shared;\nmod other;\n"),
            ("src/main.rs", "mod shared;\nmod other;\nfn main() {}\n"),
            (
                "src/shared.rs",
                "use crate::other::h;\npub fn s() { h(); }\n",
            ),
            ("src/other.rs", "pub fn h() {}\n"),
        ],
    )
    .await;
    assert_eq!(got.len(), 1, "{got:?}");
}

#[tokio::test]
async fn a_file_reached_from_roots_that_disagree_is_not_linked() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"split\"\nversion = \"0.1.0\"\n",
            ),
            // `other` is declared by lib only: from main, `shared` cannot reach it.
            ("src/lib.rs", "mod shared;\nmod other;\n"),
            ("src/main.rs", "mod shared;\nfn main() {}\n"),
            (
                "src/shared.rs",
                "use crate::other::h;\npub fn s() { h(); }\n",
            ),
            ("src/other.rs", "pub fn h() {}\n"),
        ],
    )
    .await;
    assert!(got.is_empty(), "{got:?}");
}

#[tokio::test]
async fn cfg_variants_are_all_taken_and_an_ambiguous_name_is_not_linked() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"cfgs\"\nversion = \"0.1.0\"\n",
            ),
            (
                "src/lib.rs",
                "#[cfg(unix)]\n#[path = \"unix.rs\"]\nmod imp;\n\
                 #[cfg(not(unix))]\n#[path = \"win.rs\"]\nmod imp;\n\
                 use crate::imp::thing;\npub fn c() { thing(); }\n",
            ),
            ("src/unix.rs", "pub fn thing() {}\n"),
            ("src/win.rs", "pub fn thing() {}\n"),
        ],
    )
    .await;
    assert!(got.is_empty(), "{got:?}");
}

#[tokio::test]
async fn a_changed_mod_line_moves_the_link_of_the_importer() {
    let dir = tempfile::tempdir().unwrap();
    let got = linked(
        &dir,
        &[
            ("Cargo.toml", "[package]\nname = \"moved\"\nversion = \"0.1.0\"\n"),
            (
                "src/lib.rs",
                "#[path = \"parts/odd.rs\"]\nmod renamed;\nuse crate::renamed::odd;\npub fn c() { odd(1); }\n",
            ),
            ("src/parts/odd.rs", "pub fn odd(x: i32) -> i32 { x }\n"),
            ("src/parts/even.rs", "pub fn odd(x: i32) -> i32 { x + 1 }\n"),
        ],
    )
    .await;
    assert_eq!(got.len(), 1, "{got:?}");
    let before = got[0].1.clone();

    // Only the `mod` line changes; lib.rs's text changes, the target files do not.
    write(
        dir.path(),
        "src/lib.rs",
        "#[path = \"parts/even.rs\"]\nmod renamed;\nuse crate::renamed::odd;\npub fn c() { odd(1); }\n",
    );
    assert!(sync_and_check(dir.path()).await.is_empty());
    let moved = resolved_targets(dir.path()).await;
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_ne!(moved[0].1, before, "{moved:?}");
}
