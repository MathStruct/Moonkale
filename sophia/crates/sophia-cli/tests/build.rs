//! `sophia build`, run as a command (B-120).

use std::path::Path;
use std::process::{Command, Output};

fn sophia(store: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sophia"))
        .arg("--store")
        .arg(store)
        .args(args)
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout.clone()).unwrap()
}

#[test]
fn a_folder_becomes_a_store_and_faults_leave_none() {
    let d = tempfile::tempdir().unwrap();
    let lang = d.path().join("lang");
    std::fs::create_dir(&lang).unwrap();
    let folder = lang.to_str().unwrap();
    let store = d.path().join("s.sqlite");
    let config = toml::to_string(&sophia_build::Config::current()).unwrap();
    std::fs::write(lang.join("sophialang.toml"), config).unwrap();
    let file = lang.join("a.sph");

    std::fs::write(&file, "namespace a\nconst x::Int64 = y\n").unwrap();
    let bad = sophia(&store, &["build", folder]);
    assert!(!bad.status.success());
    let said = String::from_utf8_lossy(&bad.stderr);
    assert!(said.contains("a.sph:2:18: `y` is not defined"), "{said}");
    assert!(!store.exists(), "no store for a tree with a fault");

    std::fs::write(&file, "namespace a\nconst x::Int64 = 1\n").unwrap();
    let said = out(&sophia(&store, &["build", folder]));
    assert_eq!(said, "+ a.x\n1 names: 1 added, 0 removed, 0 changed\n");
    let text = out(&sophia(&store, &["text", "a.x"]));
    assert_eq!(text, "const x::Int64 = 1\n");
    out(&sophia(&store, &["verify"]));
    let said = out(&sophia(&store, &["check"]));
    assert_eq!(said, "every definition is well-formed\n");

    std::fs::write(&file, "namespace a\nconst x::Int64 = 2\n").unwrap();
    let said = out(&sophia(&store, &["build", folder]));
    assert!(said.starts_with("~ a.x "), "{said}");
}

#[test]
fn a_folders_tests_run_without_a_store() {
    let d = tempfile::tempdir().unwrap();
    let lang = d.path().join("lang");
    std::fs::create_dir(&lang).unwrap();
    let folder = lang.to_str().unwrap();
    let store = d.path().join("s.sqlite");
    let config = toml::to_string(&sophia_build::Config::current()).unwrap();
    std::fs::write(lang.join("sophialang.toml"), config).unwrap();
    let file = lang.join("a.sph");

    std::fs::write(&file, "namespace a\ntest good = 1 + 1 == 2\n").unwrap();
    let said = out(&sophia(&store, &["test", folder]));
    assert_eq!(said, "ok     a.good\n1 tests, 0 failed\n");

    let more = "namespace a
test good = 1 + 1 == 2
test wrong = 1 + 1 == 3
test breaks = open(1) == 1
function open(x::Int64)::Int64
    ?(Int64)
end
";
    std::fs::write(&file, more).unwrap();
    let o = sophia(&store, &["test", folder]);
    assert!(!o.status.success());
    let said = String::from_utf8(o.stdout).unwrap();
    assert_eq!(
        said,
        "FAILED a.breaks: it reached a hole (in a.open)
ok     a.good
FAILED a.wrong: it is false, for 2 and 3
3 tests, 2 failed
"
    );
    assert!(!store.exists());

    // On a store, results are kept.
    out(&sophia(&store, &["build", folder]));
    for kept in ["", ", 3 known from before"] {
        let o = sophia(&store, &["test"]);
        assert!(!o.status.success());
        let said = String::from_utf8(o.stdout).unwrap();
        assert!(
            said.ends_with(&format!("\n3 tests, 2 failed{kept}\n")),
            "{said}"
        );
        assert!(said.contains("it reached a hole (in a.open)"), "{said}");
        assert!(said.starts_with("world  "), "{said}");
    }

    // In an earlier world, named by the start of its id. Nothing is kept.
    let said = sophia(&store, &["test"]).stdout;
    let said = String::from_utf8(said).unwrap();
    let world = said.lines().next().unwrap().strip_prefix("world  ");
    let o = sophia(&store, &["test", "--world", world.unwrap()]);
    let again = String::from_utf8(o.stdout).unwrap();
    assert!(again.ends_with("\n3 tests, 2 failed\n"), "{again}");
    let o = sophia(&store, &["test", "--world", "00ff"]);
    let e = String::from_utf8(o.stderr).unwrap();
    assert!(e.contains("one world 00ff"), "{e}");
}
