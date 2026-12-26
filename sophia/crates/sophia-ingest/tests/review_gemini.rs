//! Probes for the Gemini 4 Carbon review (2026-12-04) of `sophia-ingest`,
//! kept as regression tests: G-BUG-26 (names on re-ingest, duplicate
//! bindings, manifests of sources that failed) and G-BUG-28 (the Metamath
//! parser on malformed input, and reading `metamath.exe`'s output). See
//! `vault/Research/Review 2026-12-04 Gemini Carbon (external).md`.

use std::path::{Path, PathBuf};

use sophia_hash::Digest;
use sophia_ingest::conformance::{ParseOutcome, dispatch_ledger, macro_ledger, parse_ledger};
use sophia_ingest::derivative::parse_derivatives;
use sophia_ingest::expansion::read_expansions;
use sophia_ingest::layers::parse_layers;
use sophia_ingest::metamath::parse;
use sophia_ingest::module;
use sophia_ingest::source::{Manifest, ManifestFile, store_manifest};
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

/// G-BUG-25.2: a file that includes itself from inside a `module` block is a
/// cycle: each step has a new module path, so "read once per module" does not
/// stop it. It is recorded as an include that cannot be followed.
#[test]
fn an_include_cycle_through_a_module_is_recorded_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let root = package(dir.path(), "include(\"a.jl\")");
    let src = root.parent().unwrap();
    std::fs::write(
        src.join("a.jl"),
        "f() = 1\nmodule M\ninclude(\"a.jl\")\nend\n",
    )
    .unwrap();
    let d = module::discover(&root).unwrap();
    assert_eq!(d.files.len(), 2);
    assert_eq!(
        d.dynamic,
        vec![(1, vec!["Pk".to_string(), "M".to_string()])]
    );
}

/// The same file in two modules, not nested in itself, is read twice.
#[test]
fn a_file_included_into_two_modules_is_read_for_both() {
    let dir = tempfile::tempdir().unwrap();
    let root = package(
        dir.path(),
        "module A\ninclude(\"x.jl\")\nend\nmodule B\ninclude(\"x.jl\")\nend",
    );
    std::fs::write(root.parent().unwrap().join("x.jl"), "f() = 1\n").unwrap();
    let d = module::discover(&root).unwrap();
    assert_eq!(d.files.len(), 3);
    assert!(d.dynamic.is_empty());
}

/// G-BUG-25.3: the byte limit is applied before a file is read into memory.
/// The file is sparse and far larger than any allocation would succeed for.
#[test]
fn an_oversized_file_is_refused_before_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = package(dir.path(), "include(\"big.jl\")");
    std::fs::File::create(root.parent().unwrap().join("big.jl"))
        .unwrap()
        .set_len(1 << 40)
        .unwrap();
    assert!(matches!(
        module::discover(&root),
        Err(module::ModuleError::Limit(_))
    ));
}

/// G-BUG-25.1: `name` in `Project.toml` is read as TOML writes it, and a name
/// that is not a Julia identifier (a path) names no package.
#[test]
fn package_root_reads_the_name_as_toml() {
    let dir = tempfile::tempdir().unwrap();
    let pkg = dir.path().join("Pk");
    std::fs::create_dir_all(pkg.join("src")).unwrap();
    std::fs::write(pkg.join("src/Pk.jl"), "module Pk end\n").unwrap();
    std::fs::write(dir.path().join("evil.jl"), "leaked() = 1\n").unwrap();
    let root_for = |toml: &str| {
        std::fs::write(pkg.join("Project.toml"), toml).unwrap();
        module::package_root(&pkg).map(|(n, _)| n)
    };
    for good in [
        "name = \"Pk\"\n",
        "name = 'Pk'\n",
        "name = \"Pk\" # the package\n",
        "# name = \"Other\"\nuuid = \"x\"\nname=\"Pk\"\n[deps]\n",
    ] {
        assert_eq!(root_for(good).as_deref(), Some("Pk"), "{good:?}");
    }
    for bad in [
        "name = \"../../evil\"\n",
        "[extras]\nname = \"Pk\"\n",
        "name = Pk\n",
    ] {
        assert_eq!(root_for(bad), None, "{bad:?}");
    }
}

/// Issue #42: a long chain of includes is followed on a stack of its own.
#[test]
fn a_long_include_chain_does_not_overflow_the_stack() {
    let dir = tempfile::tempdir().unwrap();
    let root = package(dir.path(), "include(\"0.jl\")");
    let src = root.parent().unwrap().to_path_buf();
    for i in 0..1000 {
        std::fs::write(
            src.join(format!("{i}.jl")),
            format!("include(\"{}.jl\")\n", i + 1),
        )
        .unwrap();
    }
    std::fs::write(src.join("1000.jl"), "f() = 1\n").unwrap();
    let d = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || module::discover(&root).unwrap().files.len())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(d, 1002);
}

/// G-BUG-30: a row that is not well formed is counted, not read with a zero
/// or dropped without a word.
#[test]
fn malformed_oracle_rows_are_counted() {
    let o = parse_derivatives(
        "julia\t1.0\ntable\tbase\trrule\tx\td\nderived\tbase\tf\tFloat64\t1\tall\t-\t1\t1\t1\t1.0\n\
         instance\tbase\tf\tFloat64\tsig\tir\td\ncalls\tbase\tmany\nnonsense\n\n",
    );
    assert_eq!(o.malformed, 5);
    assert!(o.tables.is_empty() && o.derived.is_empty() && o.calls.is_empty());

    let l = parse_layers(
        "enzyme\tbase\tf\tT\tok\t1\t1\tmany\td\t1\t1\t1\td\n\
         point\tbase\tf\tT\tx\t-\t-\t1.0\nenzyme\tshort\n",
    );
    assert_eq!((l.malformed, l.enzyme.len(), l.points.len()), (3, 0, 0));
    assert_eq!(l.zygote.malformed, 0);

    let (_, records, malformed) = read_expansions(
        "method\tf.jl\t1\t1\towner\tsig\nrecord\tf.jl\tx\t1\tk\tb\tM\tyes\tok\t1\t1\t0\t\t\t\n",
    );
    assert_eq!((records.len(), malformed), (0, 2));
}

/// G-BUG-30: the oracle outputs in the tree have no malformed row.
#[test]
fn the_recorded_oracle_outputs_are_well_formed() {
    let read = |p: &str| {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/julia-semantics")
                .join(p),
        )
        .unwrap()
    };
    for p in ["rules/truth.tsv", "layers/truth.tsv", "layers/reverse.tsv"] {
        let l = parse_layers(&read(p));
        assert_eq!((l.malformed, l.zygote.malformed), (0, 0), "{p}");
    }
    let (_, _, malformed) = read_expansions(&read("expansions/truth.tsv"));
    assert_eq!(malformed, 0);
    let dir = |d: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/julia-semantics")
            .join(d)
    };
    let l = dispatch_ledger(&dir("dispatch"), &read("dispatch/truth.tsv")).unwrap();
    assert_eq!(l.malformed, 0);
    let l = macro_ledger(&dir("macros"), &read("macros/truth.tsv")).unwrap();
    assert_eq!(l.malformed, 0);
}

/// G-BUG-30: the other ledgers count what they do not compare.
#[test]
fn ledgers_count_malformed_julia_rows() {
    let dir = |d: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/julia-semantics")
            .join(d)
    };
    let l = dispatch_ledger(&dir("dispatch"), "Disp.jl\tx\ta\tb\tc\td\te\t1\t-\nshort\n").unwrap();
    assert_eq!(l.malformed, 2);
    let l = macro_ledger(
        &dir("macros"),
        "method\tMac.jl\t1\ta\tnoline\nform\tMac.jl\tx\ta\tb\tc\n",
    )
    .unwrap();
    assert_eq!(l.malformed, 2);
}

/// G-BUG-30: a manifest with more files than texts is refused, not cut short.
#[test]
fn a_manifest_needs_a_text_for_every_file() {
    let dir = tempfile::tempdir().unwrap();
    let s = store(dir.path());
    let manifest = Manifest {
        frontend: "julia".into(),
        normaliser: module::normaliser(),
        package: "Pk".into(),
        files: vec![ManifestFile {
            path: "Pk.jl".into(),
            source: Digest::of(b""),
            base_module: Vec::new(),
        }],
        dynamic: Vec::new(),
    };
    assert!(store_manifest(&s, "ingest.jl.Pk", &manifest, &[]).is_err());
    assert!(s.resolve("ingest.jl.Pk").unwrap().is_none());
}

/// G-BUG-31: a file included into two modules is compared once. (The other
/// claim, that a comment among the arguments counts as a parameter, cannot
/// be reached: the normaliser refuses a comment in a signature, and a refused
/// definition is left open before its parameters are counted.)
#[test]
fn parse_ledger_reads_each_file_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = package(
        dir.path(),
        "module A\ninclude(\"x.jl\")\nend\nmodule B\ninclude(\"x.jl\")\nend",
    );
    let text = "f(x, y) = 1\n";
    std::fs::write(root.parent().unwrap().join("x.jl"), text).unwrap();
    let truth = format!("def\tx.jl\t0\t0\t{}\tshort\tf\t2\t-\t0\n", text.len() - 2);
    let l = parse_ledger(&dir.path().join("Pk"), &truth).unwrap();
    assert_eq!(l.malformed, 0);
    let rows: Vec<_> = l
        .rows
        .iter()
        .filter(|r| r.file == "x.jl")
        .map(|r| (r.name.as_str(), r.outcome, r.detail.as_str()))
        .collect();
    assert_eq!(rows, [("f", ParseOutcome::Knows, "")]);
}
