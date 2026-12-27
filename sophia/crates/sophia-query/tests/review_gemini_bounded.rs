//! Issue 40 (G-BUG-21): the caller's side of the query worker. Stand-in
//! workers (shell scripts) play the failures. See `bounded.md`.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::time::Duration;

use sophia_query::bounded::{Bound, StoreFile, run_bounded};
use sophia_query::{Error, Limits, Rows, Strategy, prepare_text};

const MIB: u64 = 1 << 20;

/// Writes an executable script from a child process: written by this one, it
/// can fail to start with "text file busy" (see `bounded.md`).
fn write_script(path: &Path, body: &str) {
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", r#"printf '%s' "$1" > "$0" && chmod 755 "$0""#])
        .arg(path)
        .arg(body)
        .status()
        .unwrap();
    assert!(status.success(), "{status}");
}

fn run(script: &str, max_memory: u64) -> Result<Rows, Error> {
    let dir = tempfile::tempdir().unwrap();
    let worker = dir.path().join("worker");
    write_script(&worker, &format!("#!/bin/sh\n{script}\n"));
    let query = prepare_text("select p where name(p, _)").unwrap();
    let limits = Limits {
        deadline: Some(Duration::from_secs(60)),
        ..Limits::default()
    };
    run_bounded(
        &Bound::new(&worker, max_memory),
        &StoreFile::Sqlite(Path::new("unused").into()),
        &query,
        &[],
        limits,
        Strategy::Auto,
    )
}

/// The process's peak resident size in bytes.
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let kib = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    kib.unwrap()
        .trim()
        .trim_end_matches(" kB")
        .parse::<u64>()
        .unwrap()
        * 1024
}

#[test]
fn a_flood_on_stderr_is_not_kept() {
    let before = peak();
    let out = run("head -c 268435456 /dev/zero >&2; exit 1", 64 * MIB);
    assert!(matches!(out, Err(Error::Worker(_))), "{out:?}");
    let grew = peak().saturating_sub(before);
    assert!(grew < 64 * MIB, "the caller grew by {} MiB", grew / MIB);
}

#[test]
fn an_answer_larger_than_the_bound_is_refused() {
    let out = run("head -c 8388608 /dev/zero; exit 0", MIB);
    assert!(
        matches!(out, Err(Error::Worker(ref m)) if m.contains("larger than")),
        "{out:?}"
    );
}

#[test]
fn an_endless_answer_ends_before_the_deadline() {
    let start = std::time::Instant::now();
    let out = run("exec cat /dev/zero", MIB);
    assert!(
        matches!(out, Err(Error::Worker(ref m)) if m.contains("larger than")),
        "{out:?}"
    );
    assert!(start.elapsed() < Duration::from_secs(30));
}

/// What a C or C++ allocator says before it aborts under the bound.
#[test]
fn a_foreign_allocators_abort_is_the_memory_bound() {
    for message in [
        "terminate called after throwing an instance of 'std::bad_alloc'",
        "Fatal glibc error: cannot allocate memory",
        "sqlite: out of memory",
    ] {
        let out = run(&format!("echo \"{message}\" >&2; kill -ABRT $$"), 64 * MIB);
        assert!(
            matches!(out, Err(Error::MemoryBound { .. })),
            "{message}: {out:?}"
        );
    }
}

#[test]
fn another_abort_is_not_the_memory_bound() {
    let out = run("echo 'assertion failed' >&2; kill -ABRT $$", 64 * MIB);
    assert!(matches!(out, Err(Error::Worker(_))), "{out:?}");
}
