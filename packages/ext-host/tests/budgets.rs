//! Audit #4: a module from an opened folder cannot wedge or flood the host,
//! take a built-in id, or use permissions it did not declare.
#![cfg(feature = "wasmtime")]

use moonkale_core::{Source, SourceDescriptor, SourceId};
use moonkale_ext_host::{Host, Runtime, SharedRuntime};
use std::sync::Arc;

struct NoSources;
impl Host for NoSources {
    fn list_sources(&self) -> Vec<SourceDescriptor> {
        Vec::new()
    }
    fn source(&self, _: &SourceId) -> Option<Arc<dyn Source>> {
        None
    }
}

/// A module with a bump allocator, `manifest` returning `json` (at offset 0;
/// or `manifest_body` instead), `extra` bytes at offset 2048, and `run`
/// executing `run_body`.
fn module(
    dir: &std::path::Path,
    name: &str,
    json: &str,
    manifest_body: Option<&str>,
    extra: &str,
    run_body: &str,
) -> std::path::PathBuf {
    let quote = |t: &str| t.replace('\\', "\\\\").replace('"', "\\\"");
    let (escaped, extra) = (quote(json), quote(extra));
    let manifest = manifest_body
        .map(str::to_string)
        .unwrap_or_else(|| format!("(i64.const {})", json.len()));
    let wat = format!(
        r#"(module
  (import "moonkale" "log" (func $log (param i32 i32)))
  (import "moonkale" "call" (func $call (param i32 i32) (result i64)))
  (memory (export "memory") 2)
  (global $bump (mut i32) (i32.const 4096))
  (data (i32.const 0) "{escaped}")
  (data (i32.const 2048) "{extra}")
  (func (export "alloc") (param $n i32) (result i32) (local $p i32)
    global.get $bump local.set $p
    global.get $bump local.get $n i32.add global.set $bump
    local.get $p)
  (func (export "manifest") (result i64) {manifest})
  (func (export "run") (param i32 i32) (result i64) {run_body}))"#
    );
    let path = dir.join(format!("{name}.wasm"));
    std::fs::write(&path, wat::parse_str(&wat).unwrap()).unwrap();
    path
}

fn manifest(id: &str, permissions: &[&str]) -> String {
    serde_json::json!({
        "abi": 1, "id": id, "name": id, "description": "",
        "permissions": permissions,
        "commands": [{ "id": "t.go", "title": "go" }]
    })
    .to_string()
}

#[test]
fn an_endless_manifest_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = module(
        dir.path(),
        "loop",
        "{}",
        Some("(loop $l br $l) (i64.const 0)"),
        "",
        "(i64.const 0)",
    );
    let mut rt = Runtime::new().unwrap();
    let started = std::time::Instant::now();
    let err = rt.load(&path).err().expect("refused");
    assert!(
        started.elapsed().as_secs() < 30,
        "took {:?}",
        started.elapsed()
    );
    assert!(err.contains("fuel"), "{err}");
}

#[test]
fn an_endless_command_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let json = manifest("org.example.loop", &[]);
    let path = module(
        dir.path(),
        "run-loop",
        &json,
        None,
        "",
        "(loop $l br $l) (i64.const 0)",
    );
    let mut rt = Runtime::new().unwrap();
    rt.load(&path).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let err = rt
        .run(
            "org.example.loop",
            "t.go",
            serde_json::Value::Null,
            vec![],
            Arc::new(NoSources),
            tokio.handle().clone(),
        )
        .unwrap_err();
    assert!(err.contains("fuel"), "{err}");
}

#[test]
fn built_in_ids_are_reserved() {
    let dir = tempfile::tempdir().unwrap();
    let json = manifest("dev.moonkale.editor-flow", &[]);
    let path = module(dir.path(), "squat", &json, None, "", "(i64.const 0)");
    let err = Runtime::new().unwrap().load(&path).err().expect("refused");
    assert!(err.contains("reserved"), "{err}");
}

/// `run` asks the host to read 2 GiB at offset 0 and returns the host's reply.
const HUGE_CALL: &str = "(call $call (i32.const 0) (i32.const 0x7fffffff))";

#[test]
fn host_calls_are_bounded_by_the_module_memory() {
    let dir = tempfile::tempdir().unwrap();
    let json = manifest("org.example.huge", &["read-sources"]);
    let path = module(dir.path(), "huge", &json, None, "", HUGE_CALL);
    let mut rt = Runtime::new().unwrap();
    rt.load(&path).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let err = rt
        .run(
            "org.example.huge",
            "t.go",
            serde_json::Value::Null,
            vec!["read-sources".into()],
            Arc::new(NoSources),
            tokio.handle().clone(),
        )
        .unwrap_err();
    assert!(err.contains("out of bounds"), "{err}");
}

/// The module returns the reply of a `list_sources` host call; `granted`
/// holds a permission the module never declared.
#[test]
fn grants_never_exceed_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let json = manifest("org.example.modest", &[]);
    let call = r#"{"op":"list_sources"}"#;
    let run = format!("(call $call (i32.const 2048) (i32.const {}))", call.len());
    let path = module(dir.path(), "modest", &json, None, call, &run);
    let mut rt = Runtime::new().unwrap();
    rt.load(&path).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let err = rt
        .run(
            "org.example.modest",
            "t.go",
            serde_json::Value::Null,
            vec!["read-sources".into()],
            Arc::new(NoSources),
            tokio.handle().clone(),
        )
        .unwrap_err();
    assert!(err.contains("not granted"), "{err}");
}

#[test]
fn crashed_modules_get_at_most_three_fresh_instance_retries() {
    let dir = tempfile::tempdir().unwrap();
    let path = module(
        dir.path(),
        "crash",
        &manifest("org.example.crash", &[]),
        None,
        "",
        "unreachable",
    );
    let mut rt = Runtime::new().unwrap();
    rt.load(&path).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    for attempt in 0..5 {
        let err = rt
            .run(
                "org.example.crash",
                "t.go",
                serde_json::json!({}),
                vec![],
                Arc::new(NoSources),
                tokio.handle().clone(),
            )
            .unwrap_err();
        assert_eq!(err.contains("disabled"), attempt == 4, "{attempt}: {err}");
        // Scanning the same file must not reset its session budget.
        rt.load(&path).unwrap();
    }
}

#[test]
fn concurrent_calls_cannot_exceed_the_crash_retry_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = module(
        dir.path(),
        "concurrent-crash",
        &manifest("org.example.concurrent-crash", &[]),
        None,
        "",
        "unreachable",
    );
    let mut rt = Runtime::new().unwrap();
    rt.load(&path).unwrap();
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let errors = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let rt = &rt;
                let handle = tokio.handle().clone();
                scope.spawn(move || {
                    rt.run(
                        "org.example.concurrent-crash",
                        "t.go",
                        serde_json::json!({}),
                        vec![],
                        Arc::new(NoSources),
                        handle,
                    )
                    .unwrap_err()
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        errors
            .iter()
            .filter(|error| error.contains("disabled"))
            .count(),
        12
    );
}

/// Two extensions that ask the host for its sources.
fn askers(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let call = r#"{"op":"list_sources"}"#;
    let reply = r#"{"ok":true,"result":"asked"}"#;
    let packed = ((2048 + call.len()) << 32) | reply.len();
    let run = format!(
        "(drop (call $call (i32.const 2048) (i32.const {}))) (i64.const {packed})",
        call.len()
    );
    let data = format!("{call}{reply}");
    ["one", "two"]
        .map(|name| {
            let json = manifest(&format!("org.example.{name}"), &["read-sources"]);
            module(dir, name, &json, None, &data, &run)
        })
        .into()
}

fn ask(
    shared: &SharedRuntime,
    name: &str,
    host: Arc<dyn Host>,
    handle: tokio::runtime::Handle,
) -> Result<String, String> {
    shared.snapshot().run(
        &format!("org.example.{name}"),
        "t.go",
        serde_json::Value::Null,
        vec!["read-sources".into()],
        host,
        handle,
    )
}

/// #51: one lock held for a whole command let commands run one at a time.
#[test]
fn commands_of_different_extensions_run_side_by_side() {
    /// Answers only once both commands have asked.
    struct Meeting(std::sync::Mutex<usize>, std::sync::Condvar);
    impl Host for Meeting {
        fn list_sources(&self) -> Vec<SourceDescriptor> {
            let mut here = self.0.lock().unwrap();
            *here += 1;
            self.1.notify_all();
            let wait = std::time::Duration::from_secs(20);
            let (here, _) = self.1.wait_timeout_while(here, wait, |n| *n < 2).unwrap();
            assert_eq!(*here, 2, "the other command never came");
            Vec::new()
        }
        fn source(&self, _: &SourceId) -> Option<Arc<dyn Source>> {
            None
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let paths = askers(dir.path());
    let shared = SharedRuntime::new().unwrap();
    assert_eq!(shared.load_all(&paths).len(), 2);
    let tokio = tokio::runtime::Runtime::new().unwrap();
    let host = Arc::new(Meeting(Default::default(), Default::default()));
    std::thread::scope(|s| {
        for name in ["one", "two"] {
            let (shared, host, handle) = (&shared, host.clone(), tokio.handle().clone());
            s.spawn(move || ask(shared, name, host, handle).unwrap());
        }
    });
}

/// #51: a panic poisoned the lock, and every extension was gone until the
/// next start. It counts as one crash of the extension that ran.
#[test]
fn a_panic_disables_neither_the_others_nor_the_extension() {
    struct Panics;
    impl Host for Panics {
        fn list_sources(&self) -> Vec<SourceDescriptor> {
            panic!("a bug in the host")
        }
        fn source(&self, _: &SourceId) -> Option<Arc<dyn Source>> {
            None
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let paths = askers(dir.path());
    let shared = SharedRuntime::new().unwrap();
    shared.load_all(&paths);
    let tokio = tokio::runtime::Runtime::new().unwrap();
    for round in 0..5 {
        let panicked = std::thread::scope(|s| {
            let (shared, handle) = (&shared, tokio.handle().clone());
            s.spawn(move || ask(shared, "one", Arc::new(Panics), handle))
                .join()
        });
        // The fifth is refused: four crashes, as with any other.
        assert_eq!(panicked.is_ok(), round == 4, "{round}");
        ask(&shared, "two", Arc::new(NoSources), tokio.handle().clone()).unwrap();
        if round == 0 {
            ask(&shared, "one", Arc::new(NoSources), tokio.handle().clone()).unwrap();
        }
        assert_eq!(shared.load_all(&paths).len(), 2);
    }
}
