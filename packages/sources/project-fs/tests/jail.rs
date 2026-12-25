//! #5: the folder source never reads or writes outside its folder.

#[cfg(unix)]
use moonkale_core::{OpResult, Query, Source, SourceError, Transaction};
use moonkale_project_fs::tree;
#[cfg(unix)]
use moonkale_project_fs::FolderSource;
#[cfg(unix)]
use std::fs;
// Unix symlinks need no Windows Developer Mode or elevated privileges.
#[cfg(unix)]
use std::os::unix::fs::symlink;

#[cfg(unix)]
async fn by_path(src: &FolderSource, path: &str) -> Result<moonkale_core::NodeId, SourceError> {
    src.query(Query::Text {
        dialect: "path".into(),
        text: path.into(),
    })
    .await
    .map(|r| r.nodes[0].id)
}

#[test]
fn only_plain_relative_paths() {
    for ok in [
        "",
        "a.md",
        "notes/a.md",
        "./a.md",
        ".moonkale/settings.json",
    ] {
        assert!(tree::check_rel(ok).is_ok(), "{ok}");
    }
    for bad in [
        "../x",
        "a/../../x",
        "/etc/passwd",
        "a\\..\\..\\x",
        "C:\\Users\\x",
        "a\0b",
    ] {
        assert!(tree::check_rel(bad).is_err(), "{bad}");
    }
}

// #50: Git runs what `.git/config` and the hooks name.
#[tokio::test]
async fn the_git_directory_is_read_only() {
    use moonkale_core::{OpResult, Query, Source, TextPatch, Transaction};
    let dir = tempfile::tempdir().unwrap();
    let git = dir.path().join(".git");
    std::fs::create_dir(&git).unwrap();
    std::fs::write(git.join("config"), "[core]\n").unwrap();
    std::fs::write(dir.path().join("a.md"), "a\n").unwrap();
    std::fs::write(dir.path().join(".gitignore"), "x\n").unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(".git", dir.path().join("alias")).unwrap();
        std::os::unix::fs::symlink(".git/config", dir.path().join("cfg")).unwrap();
    }
    let open = |p: &std::path::Path| moonkale_project_fs::FolderSource::open(p).unwrap();
    let src = open(dir.path());
    let path = |text: &str| {
        src.query(Query::Text {
            dialect: "path".into(),
            text: text.into(),
        })
    };
    let refused = |r: Result<moonkale_core::Applied, moonkale_core::SourceError>, what: &str| {
        assert!(
            !matches!(&r, Ok(a) if matches!(a.results[0], OpResult::Ok { .. })),
            "{what}: {r:?}"
        );
    };
    let root = src.root_id();

    let mut names = vec![
        ".git/hooks/pre-commit",
        ".GIT/hooks/pre-commit",
        "sub/.git",
        "sub/.git/config",
        ".git./x",
    ];
    if cfg!(unix) {
        names.push("alias/hooks/pre-commit");
    }
    for name in names {
        refused(
            src.apply(Transaction::create_text(root, name, "x")).await,
            name,
        );
        refused(src.apply(Transaction::create_dir(root, name)).await, name);
    }
    let a = path("a.md").await.unwrap().nodes[0].id;
    refused(
        src.apply(Transaction::rename(a, ".git/info/exclude")).await,
        "move in",
    );
    let mut linked = vec![".git/config"];
    if cfg!(unix) {
        linked.push("cfg");
    }
    for name in linked {
        // Reading it is fine.
        let node = path(name).await.unwrap().nodes[0].id;
        let (text, v) = src.fetch_text(node).await.unwrap();
        assert_eq!(text, "[core]\n");
        let patch = TextPatch::whole("bad\n", text.chars().count());
        refused(
            src.apply(Transaction::write_text(node, v, patch)).await,
            name,
        );
    }
    let config = path(".git/config").await.unwrap().nodes[0].id;
    refused(
        src.apply(Transaction::rename(config, "out")).await,
        "move out",
    );
    refused(src.apply(Transaction::delete(config)).await, "delete");
    let whole = path(".git").await.unwrap().nodes[0].id;
    refused(src.apply(Transaction::delete(whole)).await, "delete .git");

    // Opened as the folder itself.
    let inside = open(&git);
    refused(
        inside
            .apply(Transaction::create_text(inside.root_id(), "x", "x"))
            .await,
        "inside",
    );

    assert_eq!(
        std::fs::read_to_string(git.join("config")).unwrap(),
        "[core]\n"
    );
    assert_eq!(std::fs::read_dir(&git).unwrap().count(), 1);

    // Names that only look alike stay writable.
    let r = src
        .apply(Transaction::create_text(root, ".github/ci.yml", "x"))
        .await
        .unwrap();
    assert!(matches!(r.results[0], OpResult::Ok { .. }), "{r:?}");
    let ignore = path(".gitignore").await.unwrap().nodes[0].id;
    let (_, v) = src.fetch_text(ignore).await.unwrap();
    let r = src
        .apply(Transaction::write_text(
            ignore,
            v,
            TextPatch::whole("y\n", 2),
        ))
        .await
        .unwrap();
    assert!(matches!(r.results[0], OpResult::Ok { .. }), "{r:?}");
}

// Unix symlink fixtures require privileges or Developer Mode on Windows.
#[cfg(unix)]
#[tokio::test]
async fn links_leading_outside_are_not_followed() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.txt"), "hunter2\n").unwrap();
    fs::create_dir(outside.path().join("dir")).unwrap();
    fs::write(outside.path().join("dir/inner.txt"), "inner\n").unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("real.md"), "inside\n").unwrap();
    symlink(
        outside.path().join("secret.txt"),
        dir.path().join("leak.md"),
    )
    .unwrap();
    symlink(outside.path().join("dir"), dir.path().join("linked")).unwrap();
    symlink(dir.path().join("real.md"), dir.path().join("alias.md")).unwrap();
    symlink(
        outside.path().join("nowhere.txt"),
        dir.path().join("dangling.md"),
    )
    .unwrap();
    let src = FolderSource::open(dir.path()).unwrap();

    // A file link to outside: listed, but neither stat'ed nor read.
    assert!(by_path(&src, "leak.md").await.is_err());
    // Through the tree: the Children listing shows it; fetching it fails.
    let root = src.query(Query::Children(src.root_id())).await.unwrap();
    let leak = root
        .nodes
        .iter()
        .find(|n| n.label == "leak.md")
        .map(|n| n.id)
        .expect("the link is listed");
    let r = src.fetch_text(leak).await;
    assert!(r.is_err(), "{r:?}");
    // A directory link to outside: not listed into.
    let linked = root
        .nodes
        .iter()
        .find(|n| n.label == "linked")
        .map(|n| n.id)
        .expect("the directory link is listed");
    let r = src.query(Query::Children(linked)).await;
    assert!(r.is_err(), "{r:?}");
    assert!(by_path(&src, "linked/inner.txt").await.is_err());
    let ls = src
        .query(Query::Text {
            dialect: "ls".into(),
            text: "linked".into(),
        })
        .await;
    assert!(ls.map(|r| r.nodes.is_empty()).unwrap_or(true));

    // A link within the folder is fine.
    let alias = by_path(&src, "alias.md").await.unwrap();
    assert_eq!(src.fetch_text(alias).await.unwrap().0, "inside\n");

    // Creating through a link (dangling or outside) never writes outside.
    let r = src
        .apply(Transaction::create_text(
            src.root_id(),
            "linked/new.md",
            "x",
        ))
        .await
        .unwrap();
    assert!(
        matches!(r.results[0], OpResult::Refused { .. }),
        "{:?}",
        r.results[0]
    );
    assert!(!outside.path().join("dir/new.md").exists());
    let r = src
        .apply(Transaction::create_text(src.root_id(), "dangling.md", "x"))
        .await
        .unwrap();
    assert!(matches!(r.results[0], OpResult::Refused { .. }));
    assert!(!outside.path().join("nowhere.txt").exists());

    // But a bad link can be removed: delete moves the link, not its target.
    let r = src.apply(Transaction::delete(leak)).await.unwrap();
    assert!(
        matches!(r.results[0], OpResult::Ok { .. }),
        "{:?}",
        r.results[0]
    );
    assert!(fs::symlink_metadata(dir.path().join("leak.md")).is_err());
    assert_eq!(
        fs::read_to_string(outside.path().join("secret.txt")).unwrap(),
        "hunter2\n"
    );
}

// #48: a save goes through a link to its target, and never outside.
#[cfg(unix)]
#[tokio::test]
async fn saving_through_a_link_edits_its_target() {
    use moonkale_core::TextPatch;
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret.txt");
    fs::write(&secret, "hunter2\n").unwrap();
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("notes")).unwrap();
    fs::write(dir.path().join("notes/real.md"), "one\n").unwrap();
    let link = dir.path().join("link.md");
    symlink("notes/real.md", &link).unwrap();
    let src = FolderSource::open(dir.path()).unwrap();
    let id = by_path(&src, "link.md").await.unwrap();
    let save = |v, text: &str, old: &str| {
        src.apply(Transaction::write_text(
            id,
            v,
            TextPatch::whole(text, old.chars().count()),
        ))
    };

    let (text, v) = src.fetch_text(id).await.unwrap();
    let r = save(v, "two\n", &text).await.unwrap();
    assert!(
        matches!(r.results[0], OpResult::Ok { .. }),
        "{:?}",
        r.results[0]
    );
    assert_eq!(
        fs::read_link(&link).unwrap().to_str(),
        Some("notes/real.md")
    );
    assert_eq!(
        fs::read_to_string(dir.path().join("notes/real.md")).unwrap(),
        "two\n"
    );
    // The version returned is the one the next save starts from.
    let (text, v) = src.fetch_text(id).await.unwrap();
    assert_eq!(text, "two\n");

    // The link now leads outside: refused, both files as they were.
    fs::remove_file(&link).unwrap();
    symlink(&secret, &link).unwrap();
    let r = save(v, "three\n", &text).await;
    assert!(
        !matches!(&r, Ok(a) if matches!(a.results[0], OpResult::Ok { .. })),
        "{r:?}"
    );
    assert_eq!(fs::read_to_string(&secret).unwrap(), "hunter2\n");
    assert_eq!(
        fs::read_to_string(dir.path().join("notes/real.md")).unwrap(),
        "two\n"
    );
}

// #51: deleting through a linked trash moved files out of the folder.
#[cfg(unix)]
#[tokio::test]
async fn a_linked_trash_is_refused() {
    for link in [".moonkale", ".moonkale/trash"] {
        let outside = tempfile::tempdir().unwrap();
        // What pruning would take for trash older than 30 days.
        fs::create_dir_all(outside.path().join("1000")).unwrap();
        fs::create_dir_all(outside.path().join("trash/1000")).unwrap();
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.md"), "a\n").unwrap();
        if link.contains('/') {
            fs::create_dir(dir.path().join(".moonkale")).unwrap();
        }
        symlink(outside.path(), dir.path().join(link)).unwrap();
        let src = match FolderSource::open(dir.path()) {
            Ok(src) => src,
            // Such a folder is not even opened (its settings are in there).
            Err(_) if link == ".moonkale" => continue,
            Err(e) => panic!("{e}"),
        };
        let id = by_path(&src, "a.md").await.unwrap();
        let r = src.apply(Transaction::delete(id)).await;
        assert!(
            !matches!(&r, Ok(a) if matches!(a.results[0], OpResult::Ok { .. })),
            "{link}: {r:?}"
        );
        assert_eq!(fs::read_to_string(dir.path().join("a.md")).unwrap(), "a\n");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 2, "{link}");
        assert!(outside.path().join("trash/1000").exists());
    }
}
