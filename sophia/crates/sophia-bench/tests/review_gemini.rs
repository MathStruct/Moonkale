//! Issue 41 (G-BUG-24): the benchmark programs' arguments. See
//! `sophia_bench.md`.

use std::path::Path;
use std::process::{Command, Output};

const REPORT: &str = env!("CARGO_BIN_EXE_sophia-bench-report");
const MCP: &str = env!("CARGO_BIN_EXE_sophia-bench-mcp");
const CHECK: &str = env!("CARGO_BIN_EXE_sophia-mm-check");
const TRUST: &str = env!("CARGO_BIN_EXE_sophia-mm-trust");

fn run(exe: &str, dir: &Path, args: &[&str]) -> Output {
    Command::new(exe)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

/// Exit 2 and a message, not a panic (101).
fn refused(exe: &str, args: &[&str], says: &str) {
    let dir = tempfile::tempdir().unwrap();
    let out = run(exe, dir.path(), args);
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{exe} {args:?}: {err}");
    assert!(err.contains(says), "{exe} {args:?}: {err}");
}

#[test]
fn missing_arguments_print_the_usage() {
    refused(CHECK, &[], "usage: sophia-mm-check");
    refused(TRUST, &[], "usage: sophia-mm-trust");
    refused(CHECK, &["--exe", "metamath"], "usage: sophia-mm-check");
    refused(TRUST, &["--exe", "metamath"], "usage: sophia-mm-trust");
}

#[test]
fn zero_is_refused() {
    refused(REPORT, &["--sizes", "0"], "--sizes");
    refused(REPORT, &["--sizes", "1000,0"], "--sizes");
    refused(MCP, &["--runs", "0"], "--runs");
    refused(MCP, &["--size", "0"], "--size");
    refused(TRUST, &["--exe", "m", "x.mm", "--runs", "0"], "--runs");
}

#[test]
fn a_flag_without_its_value_is_refused() {
    refused(REPORT, &["--sizes"], "--sizes needs a value");
    refused(MCP, &["--runs"], "--runs needs a value");
    refused(
        CHECK,
        &["--exe", "m", "x.mm", "--sample"],
        "--sample needs a value",
    );
    refused(
        TRUST,
        &["--exe", "m", "x.mm", "--runs"],
        "--runs needs a value",
    );
}

/// A database named without a directory: metamath.exe is started in `.`.
#[cfg(unix)]
#[test]
fn a_bare_file_name_is_accepted() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("metamath");
    std::fs::write(
        &exe,
        "#!/bin/sh\ncat >/dev/null\necho 'Metamath - Version 0.0'\necho 'All proofs in the database were verified.'\n",
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        dir.path().join("t.mm"),
        "$c |- wff T $.\nax $a wff T $.\nth $p wff T $= ax $.\n",
    )
    .unwrap();
    let exe = exe.to_str().unwrap();
    for (bin, extra) in [
        (CHECK, &["--sample", "1"][..]),
        (TRUST, &["--runs", "1", "--taint", "th", "--dir", "."]),
    ] {
        let args = [&["--exe", exe, "t.mm"][..], extra].concat();
        let out = run(bin, dir.path(), &args);
        assert!(out.status.success(), "{bin}: {out:?}");
    }
}
