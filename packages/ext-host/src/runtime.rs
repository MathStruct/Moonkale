//! wasmtime runtime for ABI v1 core modules (native only).

use crate::abi::{HostCall, HostReply, RunReply, RunRequest, WasmManifest, ABI_VERSION};
use moonkale_core::{NodeId, Query, Source, SourceDescriptor, SourceId};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc, Mutex,
};
use wasmtime::{
    Caller, Config, Engine, Extern, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

/// Budgets (audit #4): a module from an opened folder must not wedge the host.
/// Fuel is roughly one unit per wasm instruction; host calls (source queries)
/// do not consume it.
pub const MANIFEST_FUEL: u64 = 50_000_000;
/// Per command run: a few seconds of pure computation.
pub const RUN_FUEL: u64 = 5_000_000_000;
/// Linear memory per instance.
pub const MEMORY_BYTES: usize = 256 << 20;

fn limits() -> StoreLimits {
    StoreLimitsBuilder::new()
        .memory_size(MEMORY_BYTES)
        .instances(1)
        .tables(4)
        .memories(1)
        .build()
}

/// Ids in this namespace belong to the built-in extensions.
const RESERVED_PREFIX: &str = "dev.moonkale.";

/// What the host offers to extensions (implemented over a source registry).
pub trait Host: Send + Sync {
    fn list_sources(&self) -> Vec<SourceDescriptor>;
    fn source(&self, id: &SourceId) -> Option<Arc<dyn Source>>;
}

/// A loaded module with its manifest; instantiated per call (cheap for
/// small modules, and every run starts from a clean state).
#[derive(Clone)]
pub struct LoadedExtension {
    pub path: PathBuf,
    pub manifest: WasmManifest,
    module: Module,
    // Runs stop at 4, so the counter never nears overflow.
    crashes: Arc<AtomicU8>,
    run_lock: Arc<Mutex<()>>,
}

///
/// A copy is cheap and shares the modules, their crash counts and their
/// locks: see [`SharedRuntime`].
#[derive(Clone)]
pub struct Runtime {
    engine: Engine,
    pub extensions: Vec<LoadedExtension>,
}

/// The extensions of a process. Its lock is held to look at the list, never
/// while a command runs or a module compiles (#51): commands of different
/// extensions run side by side, and a panic in one disables nothing else.
pub struct SharedRuntime {
    current: Mutex<Runtime>,
    loading: Mutex<()>,
}

impl SharedRuntime {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            current: Mutex::new(Runtime::new()?),
            loading: Mutex::new(()),
        })
    }

    /// The extensions as they are now.
    pub fn snapshot(&self) -> Runtime {
        self.current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Load (or reload) `paths`; the manifests of everything loaded. What
    /// does not load is reported and left out.
    pub fn load_all(&self, paths: &[PathBuf]) -> Vec<WasmManifest> {
        let _loading = self.loading.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = self.snapshot();
        for path in paths {
            if let Err(e) = next.load(path) {
                eprintln!("moonkale: extension {}: {e}", path.display());
            }
        }
        let manifests = next.extensions.iter().map(|e| e.manifest.clone()).collect();
        *self.current.lock().unwrap_or_else(|e| e.into_inner()) = next;
        manifests
    }
}

struct State {
    limits: StoreLimits,
    host: Arc<dyn Host>,
    granted: Vec<String>,
    handle: tokio::runtime::Handle,
    log_prefix: String,
}

impl Runtime {
    pub fn new() -> Result<Self, String> {
        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config).map_err(|e| e.to_string())?;
        Ok(Self {
            engine,
            extensions: Vec::new(),
        })
    }

    /// Load one `.wasm`; reads its manifest right away.
    pub fn load(&mut self, path: &Path) -> Result<&LoadedExtension, String> {
        let module = Module::from_file(&self.engine, path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let manifest = self.read_manifest(&module)?;
        if manifest.abi != ABI_VERSION {
            return Err(format!(
                "{}: ABI {} (host speaks {ABI_VERSION})",
                path.display(),
                manifest.abi
            ));
        }
        if manifest.id.is_empty() {
            return Err(format!("{}: manifest has no id", path.display()));
        }
        if manifest.id.starts_with(RESERVED_PREFIX) {
            return Err(format!(
                "{}: the id {} is reserved for built-in extensions",
                path.display(),
                manifest.id
            ));
        }
        // An id belongs to the file that loaded it first (Milestone 18 phase
        // 4.5, audit #4): `discover` lists the user's config directory before
        // the folder, so a folder's module cannot take the id — and with it
        // the grants — of a module the user installed. Reloading the same
        // file is fine.
        if let Some(other) = self
            .extensions
            .iter()
            .find(|e| e.manifest.id == manifest.id && e.path != path)
        {
            return Err(format!(
                "{}: the id {} is taken by {}",
                path.display(),
                manifest.id,
                other.path.display()
            ));
        }
        let (crashes, run_lock) = self
            .extensions
            .iter()
            .find(|e| e.manifest.id == manifest.id)
            .map(|e| (e.crashes.clone(), e.run_lock.clone()))
            .unwrap_or_default();
        self.extensions.retain(|e| e.manifest.id != manifest.id);
        self.extensions.push(LoadedExtension {
            path: path.to_path_buf(),
            manifest,
            module,
            crashes,
            run_lock,
        });
        Ok(self.extensions.last().unwrap())
    }

    fn read_manifest(&self, module: &Module) -> Result<WasmManifest, String> {
        let mut store = Store::new(&self.engine, limits());
        store.limiter(|l| l);
        store.set_fuel(MANIFEST_FUEL).map_err(|e| e.to_string())?;
        let mut linker: Linker<StoreLimits> = Linker::new(&self.engine);
        // The manifest must not need host calls: stub them.
        linker
            .func_wrap(
                "moonkale",
                "log",
                |_caller: Caller<'_, StoreLimits>, _p: i32, _l: i32| {},
            )
            .map_err(|e| e.to_string())?;
        linker
            .func_wrap(
                "moonkale",
                "call",
                |_caller: Caller<'_, StoreLimits>, _p: i32, _l: i32| -> i64 { 0 },
            )
            .map_err(|e| e.to_string())?;
        let instance = linker
            .instantiate(&mut store, module)
            .map_err(|e| e.to_string())?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("module exports no memory")?;
        let manifest: TypedFunc<(), i64> = instance
            .get_typed_func(&mut store, "manifest")
            .map_err(|e| format!("manifest export: {e}"))?;
        let packed = manifest.call(&mut store, ()).map_err(trapped)?;
        let json = read_packed(&memory, &store, packed)?;
        serde_json::from_str(&json).map_err(|e| format!("manifest JSON: {e}"))
    }

    /// Run a command with the given granted permissions. Blocking: call it
    /// from `spawn_blocking` (host calls block on the given runtime handle).
    pub fn run(
        &self,
        ext_id: &str,
        command: &str,
        args: serde_json::Value,
        granted: Vec<String>,
        host: Arc<dyn Host>,
        handle: tokio::runtime::Handle,
    ) -> Result<String, String> {
        let ext = self
            .extensions
            .iter()
            .find(|e| e.manifest.id == ext_id)
            .ok_or_else(|| format!("unknown extension {ext_id}"))?;
        // Serialize per module so concurrent callers cannot bypass the retry budget.
        // A run that panicked left nothing behind but its crash (#51).
        let _invocation = ext.run_lock.lock().unwrap_or_else(|poisoned| {
            ext.run_lock.clear_poison();
            ext.crashes.fetch_add(1, Ordering::Relaxed);
            poisoned.into_inner()
        });
        // Initial failure plus at most three fresh-instance attempts. Never
        // replay a command automatically: it may have performed host calls.
        if ext.crashes.load(Ordering::Relaxed) >= 4 {
            return Err("extension disabled after repeated crashes".into());
        }
        if !ext.manifest.commands.iter().any(|c| c.id == command) {
            return Err(format!("{ext_id} has no command {command}"));
        }
        // Never more than the module asked for, whatever the caller grants.
        let granted: Vec<String> = granted
            .into_iter()
            .filter(|g| ext.manifest.permissions.contains(g))
            .collect();
        let mut store = Store::new(
            &self.engine,
            State {
                limits: limits(),
                host,
                granted,
                handle,
                log_prefix: ext.manifest.id.clone(),
            },
        );
        store.limiter(|s| &mut s.limits);
        store.set_fuel(RUN_FUEL).map_err(|e| e.to_string())?;
        let mut linker: Linker<State> = Linker::new(&self.engine);
        linker
            .func_wrap(
                "moonkale",
                "log",
                |mut caller: Caller<'_, State>, ptr: i32, len: i32| {
                    if let Some(memory) = memory_of(&mut caller) {
                        if let Ok(text) = read(&memory, &caller, ptr, len) {
                            eprintln!("[ext {}] {text}", caller.data().log_prefix);
                        }
                    }
                },
            )
            .map_err(|e| e.to_string())?;
        linker
            .func_wrap(
                "moonkale",
                "call",
                |mut caller: Caller<'_, State>, ptr: i32, len: i32| -> i64 {
                    let Some(memory) = memory_of(&mut caller) else {
                        return 0;
                    };
                    let reply = match read(&memory, &caller, ptr, len)
                        .map_err(HostReply::err)
                        .and_then(|json| {
                            serde_json::from_str::<HostCall>(&json)
                                .map_err(|e| HostReply::err(format!("bad host call: {e}")))
                        }) {
                        Ok(call) => handle_call(caller.data(), call),
                        Err(reply) => reply,
                    };
                    let json = serde_json::to_string(&reply)
                        .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"encode\"}".into());
                    write_packed(&mut caller, &memory, &json).unwrap_or(0)
                },
            )
            .map_err(|e| e.to_string())?;
        let instance = linker.instantiate(&mut store, &ext.module).map_err(|_| {
            ext.crashes.fetch_add(1, Ordering::Relaxed);
            "extension instantiation failed".to_string()
        })?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or("module exports no memory")?;
        let request = serde_json::to_string(&RunRequest {
            command: command.to_string(),
            args,
        })
        .unwrap();
        let alloc: TypedFunc<i32, i32> = instance
            .get_typed_func(&mut store, "alloc")
            .map_err(|e| format!("alloc export: {e}"))?;
        let ptr = alloc.call(&mut store, request.len() as i32).map_err(|_| {
            ext.crashes.fetch_add(1, Ordering::Relaxed);
            "extension allocation failed".to_string()
        })?;
        memory
            .write(&mut store, ptr as usize, request.as_bytes())
            .map_err(|e| e.to_string())?;
        let run: TypedFunc<(i32, i32), i64> = instance
            .get_typed_func(&mut store, "run")
            .map_err(|e| format!("run export: {e}"))?;
        let packed = run
            .call(&mut store, (ptr, request.len() as i32))
            .map_err(|_e| {
                ext.crashes.fetch_add(1, Ordering::Relaxed);
                "extension trapped (fuel or runtime failure); a fresh instance will be used next time (at most three retries)".to_string()
            })?;
        let json = read_packed(&memory, &store, packed)?;
        let reply: RunReply =
            serde_json::from_str(&json).map_err(|e| format!("reply JSON: {e}: {json}"))?;
        reply.into_result()
    }
}

/// A trap as text; running out of fuel or memory is named as such.
fn trapped(e: wasmtime::Error) -> String {
    match e.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::OutOfFuel) => {
            "stopped: it used up its computation budget (fuel)".into()
        }
        _ => format!("{e:#}"),
    }
}

fn handle_call(state: &State, call: HostCall) -> HostReply {
    let needed = call.permission();
    if !state.granted.iter().any(|g| g == needed) {
        return HostReply::err(format!(
            "permission {needed} not granted (Settings → Extensions)"
        ));
    }
    match call {
        HostCall::ListSources => {
            HostReply::ok(serde_json::to_value(state.host.list_sources()).unwrap_or_default())
        }
        HostCall::Query { source, query } => {
            let Some(src) = state.host.source(&SourceId::new(source)) else {
                return HostReply::err("unknown source");
            };
            let query: Query = match serde_json::from_value(query) {
                Ok(q) => q,
                Err(e) => return HostReply::err(format!("bad query: {e}")),
            };
            match state.handle.block_on(src.query(query)) {
                Ok(res) => HostReply::ok(serde_json::to_value(res).unwrap_or_default()),
                Err(e) => HostReply::err(e.to_string()),
            }
        }
        HostCall::FetchText { source, node } => {
            let Some(src) = state.host.source(&SourceId::new(source)) else {
                return HostReply::err("unknown source");
            };
            let Ok(node) = node.parse::<NodeId>() else {
                return HostReply::err("bad node id");
            };
            match state.handle.block_on(src.fetch_text(node)) {
                Ok((text, _)) => HostReply::ok(serde_json::Value::String(text)),
                Err(e) => HostReply::err(e.to_string()),
            }
        }
    }
}

fn memory_of(caller: &mut Caller<'_, State>) -> Option<Memory> {
    match caller.get_export("memory") {
        Some(Extern::Memory(m)) => Some(m),
        _ => None,
    }
}

fn read(
    memory: &Memory,
    store: impl wasmtime::AsContext,
    ptr: i32,
    len: i32,
) -> Result<String, String> {
    // Bounded by the module's memory before allocating (#4: a guest-chosen
    // length allocated up to 2 GiB on the host).
    let (start, len) = (ptr.max(0) as usize, len.max(0) as usize);
    if start
        .checked_add(len)
        .is_none_or(|end| end > memory.data_size(&store))
    {
        return Err(format!("out of bounds: {len} bytes at {start}"));
    }
    let mut buf = vec![0u8; len];
    memory
        .read(&store, start, &mut buf)
        .map_err(|e| e.to_string())?;
    String::from_utf8(buf).map_err(|e| e.to_string())
}

fn read_packed(
    memory: &Memory,
    store: impl wasmtime::AsContext,
    packed: i64,
) -> Result<String, String> {
    let ptr = (packed >> 32) as i32;
    let len = (packed & 0xffff_ffff) as i32;
    read(memory, store, ptr, len)
}

fn write_packed(
    caller: &mut Caller<'_, State>,
    memory: &Memory,
    text: &str,
) -> Result<i64, String> {
    let alloc = match caller.get_export("alloc") {
        Some(Extern::Func(f)) => f.typed::<i32, i32>(&*caller).map_err(|e| e.to_string())?,
        _ => return Err("no alloc".into()),
    };
    let ptr = alloc
        .call(&mut *caller, text.len() as i32)
        .map_err(|e| e.to_string())?;
    memory
        .write(&mut *caller, ptr as usize, text.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(((ptr as i64) << 32) | (text.len() as i64))
}

/// `*.wasm` files in the user's extension directory and the folder's
/// `.moonkale/extensions`.
pub fn discover(config_dir: Option<&Path>, folder: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let dirs = [
        config_dir.map(|d| d.join("extensions")),
        folder.map(|f| f.join(".moonkale/extensions")),
    ];
    for dir in dirs.into_iter().flatten() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut files: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "wasm"))
                .collect();
            files.sort();
            out.extend(files);
        }
    }
    out
}
