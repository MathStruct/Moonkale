//! Probes for the Gemini 4 Carbon review (2026-12-04) of `sophia-ingest`,
//! kept as regression tests: G-BUG-26 (names on re-ingest, duplicate
//! bindings, manifests of sources that failed) and G-BUG-28 (the Metamath
//! parser on malformed input, and reading `metamath.exe`'s output). See
//! `vault/Research/Review 2026-12-04 Gemini Carbon (external).md`.

use std::path::{Path, PathBuf};

use sophia_hash::Digest;
use sophia_ingest::metamath::parse;
use sophia_store::{Store, sqlite::Sqlite};

const DEMO: &str = r#"
$c 0 + = -> ( ) term wff |- $.
$v t r s P Q $.
tt $f term t $.  tr $f term r $.  ts $f term s $.  wp $f wff P $.  wq $f wff Q $.
tze $a term 0 $.
tpl $a term ( t + r ) $.
weq $a wff t = r $.
wim $a wff ( P -> Q ) $.
a1 $a |- ( t = r -> ( t = s -> r = s ) ) $.
a2 $a |- ( t + 0 ) = t $.
${ min $e |- P $.  maj $e |- ( P -> Q ) $.  mp $a |- Q $. $}
th1 $p |- t = t $=
  tt tze tpl tt weq tt tt weq tt a2 tt tze tpl tt weq tt tze tpl tt weq tt tt
  weq wim tt a2 tt tze tpl tt tt a1 mp mp $.
"#;

const PROOF: &str = "  tt tze tpl tt weq tt tt weq tt a2 tt tze tpl tt weq tt tze tpl tt weq tt tt\n  weq wim tt a2 tt tze tpl tt tt a1 mp mp $.";

fn store(dir: &Path) -> Store<Sqlite> {
    Store::new(Sqlite::open(dir.join("s.sqlite")).unwrap())
}

/// A package `Pk` whose `src/Pk.jl` is `module Pk` around `body`.
fn package(dir: &Path, body: &str) -> PathBuf {
    let p = dir.join("Pk");
    std::fs::create_dir_all(p.join("src")).unwrap();
    std::fs::write(p.join("Project.toml"), "name = \"Pk\"\n").unwrap();
    std::fs::write(p.join("src/Pk.jl"), format!("module Pk\n{body}\nend\n")).unwrap();
    p.join("src/Pk.jl")
}

fn target(s: &Store<Sqlite>, path: &str) -> Digest {
    s.resolve(path)
        .unwrap()
        .unwrap_or_else(|| panic!("no {path}"))
        .target
        .digest()
}

/// The id `body` alone gives `jl.Pk.<name>` in a fresh store.
fn fresh(body: &str, name: &str) -> Digest {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    sophia_ingest::store_module(&s, "Pk", &package(dir.path(), body)).unwrap();
    target(&s, &format!("jl.Pk.{name}"))
}

/// G-BUG-26.1: ingesting a changed package again moves its names to the
/// new content.
#[test]
fn reingest_moves_names() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let root = package(dir.path(), "const A = 1");
    sophia_ingest::store_module(&s, "Pk", &root).unwrap();
    assert_eq!(target(&s, "jl.Pk.A"), fresh("const A = 1", "A"));
    package(dir.path(), "const A = 2");
    sophia_ingest::store_module(&s, "Pk", &root).unwrap();
    assert_eq!(target(&s, "jl.Pk.A"), fresh("const A = 2", "A"));
    // Unchanged, a third ingest changes nothing.
    let seq = s.last_seq().unwrap();
    sophia_ingest::store_module(&s, "Pk", &root).unwrap();
    assert_eq!(target(&s, "jl.Pk.A"), fresh("const A = 2", "A"));
    assert!(s.resolve("jl.Pk.A").unwrap().unwrap().seq <= seq);
}

/// G-BUG-26.2: a name bound twice is the last binding, as Julia evaluates
/// top-level code in order.
#[test]
fn the_last_binding_wins() {
    assert_eq!(
        fresh("const A = 1\nconst A = 2", "A"),
        fresh("const A = 2", "A")
    );
}

/// G-BUG-26.3: a database that does not parse leaves no manifest.
#[test]
fn a_failed_metamath_parse_stores_no_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let broken = DEMO.replace(PROOF, "tt nosuchlabel $.");
    assert!(sophia_ingest::store_metamath_source(&s, "demo", &broken, 100).is_err());
    let name = sophia_ingest::source::manifest_name("mm", "demo");
    assert!(s.resolve(&name).unwrap().is_none(), "{name} was stored");
}

/// G-BUG-28.1: malformed compressed proofs are errors, not panics or
/// silently accepted steps.
#[test]
fn malformed_compressed_proofs_are_refused() {
    let with = |letters: &str| DEMO.replace(PROOF, &format!("( tze ) {letters} $."));
    // overflow of the step number
    assert!(parse(&with(&format!("{}A", "Y".repeat(40)))).is_err());
    // a number never ended by A–T
    assert!(parse(&with("BU")).is_err());
    // a saved step that was never saved (m = 1 hypothesis, n = 1 label)
    assert!(parse(&with("C")).is_err());
    assert!(parse(&with("BZC")).is_ok());
    // a save before any step, or twice (Codex's review)
    assert!(parse(&with("ZA")).is_err());
    assert!(parse(&with("BZZC")).is_err());
    // a number interrupted by `?` or `Z` (Codex's review)
    assert!(parse(&with("U?A")).is_err());
    assert!(parse(&with("BUZA")).is_err());
    assert!(parse(&with("B?")).is_ok());
}

/// G-BUG-28.2: an unclosed comment or block is an error.
#[test]
fn unclosed_comments_and_blocks_are_refused() {
    assert!(parse(&format!("{DEMO}\n$( never closed")).is_err());
    assert!(parse(&format!("{DEMO}\n${{")).is_err());
    assert!(parse(&format!("{DEMO}\n$( closed $)")).is_ok());
    // a block opener inside a statement (Codex's review)
    assert!(parse("$c wff $. ax $a wff ${ $.").is_err());
}

/// G-BUG-28.3: `$v` is scoped by `${ … $}`; a variable is declared again
/// only once it is inactive; a `$d` pairs distinct variables.
#[test]
fn variables_are_scoped() {
    let base = "$c wff $.\n";
    assert!(parse(&format!("{base}${{ $v x $. $}}\n${{ $v x $. $}}")).is_ok());
    assert!(parse(&format!("{base}$v x $.\n${{ $v x $. $}}")).is_err());
    assert!(parse(&format!("{base}$v x y $.\n$d x y $.")).is_ok());
    assert!(parse(&format!("{base}$v x $.\n$d x x $.")).is_err());
}

/// G-BUG-28.4: `metamath.exe` output that shows no verification (the file
/// was not read) is an error, never "no proof failed". The texts are
/// metamath.exe 0.198's (2026-12-07).
#[test]
fn metamath_output_without_a_verification_is_an_error() {
    use sophia_ingest::trust::metamath_verify_failures as f;
    let missing = "MM> ?Sorry, couldn't open the file \"missing.mm\".\n\
                   MM> ?No source file has been read in.  Use READ first.\nMM> ";
    assert!(f(missing).is_err());
    assert!(f("").is_err());
    let ok = "MM> 0 10%  20%\n....\nAll proofs in the database were verified in 0.00 s.\nMM> ";
    assert!(f(ok).unwrap().is_empty());
    let bad = "?Error on line 13 of file \"bad.mm\" at statement 19, label \"th1\", type \"$p\":\n\
               It should contain exactly one entry.\nMM> ";
    assert_eq!(f(bad).unwrap(), ["th1".to_string()].into());
    // An incomplete proof is only a warning to metamath.exe (Codex's review).
    let incomplete = "?Error on line 3 of file \"inc.mm\" at statement 3, label \"bad\", type \"$p\":\n\
                      .............\n\
                      Warning: The following $p statement(s) were not proved:  todo\nMM> ";
    assert_eq!(
        f(incomplete).unwrap(),
        ["bad".to_string(), "todo".to_string()].into()
    );
    assert_eq!(
        f("Warning: The following $p statement(s) were not proved:  todo other\nMM> ").unwrap(),
        ["other".to_string(), "todo".to_string()].into()
    );
}

/// Codex's review of the G-BUG-26 fix: definitions are ordered by file, not
/// by evaluation, so a binding in an included file that runs before the
/// root's own is still taken as the later one. B-100.
#[test]
#[ignore = "B-100: bindings across include are not in evaluation order"]
fn the_last_binding_wins_across_include() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let root = package(dir.path(), "include(\"a.jl\")\nconst A = 2");
    std::fs::write(root.parent().unwrap().join("a.jl"), "const A = 1\n").unwrap();
    sophia_ingest::store_module(&s, "Pk", &root).unwrap();
    assert_eq!(target(&s, "jl.Pk.A"), fresh("const A = 2", "A"));
}
