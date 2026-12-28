//! Web entrypoint. The folder lives on the server: `RemoteSource` over the
//! `api` server functions. No native window, so no `WindowControls`. Tabs
//! and windows of the same origin form one session over `BroadcastChannel`.

use dioxus::prelude::*;
use moonkale_core::{Source, SourceDescriptor};
use moonkale_shell::{
    AttachFuture, Frame, OpenFolderFuture, SessionBus, SessionMessage, Shell, ShellConfig,
    WorkspaceConfig,
};
use std::rc::Rc;
use std::sync::Arc;

const FAVICON: Asset = asset!("/assets/favicon.ico");
const ICON_PNG: Asset = asset!("/assets/icon.png");
const MAIN_CSS: Asset = asset!("/assets/main.css");

/// The client directory to serve, given the executable's path: the dx
/// convention first (`<exe>/public`, what `dx serve` and the SSH upload
/// produce), then the packaged layouts. `exists` is the probe so this is
/// testable without a filesystem.
#[cfg(feature = "server")]
fn public_dir(
    exe: &std::path::Path,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    let dir = exe.parent()?;
    let candidates = [
        dir.join("public"),
        dir.join("../lib/Moonkale/public"),
        std::path::PathBuf::from("/usr/lib/Moonkale/public"),
        std::path::PathBuf::from("/usr/local/lib/Moonkale/public"),
    ];
    candidates
        .into_iter()
        .find(|c| exists(&c.join("index.html")))
}

#[cfg(feature = "server")]
fn set_public_path() {
    if std::env::var_os("DIOXUS_PUBLIC_PATH").is_some() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    match public_dir(&exe, |p| p.exists()) {
        Some(dir) => std::env::set_var("DIOXUS_PUBLIC_PATH", dir),
        None => {
            // No client anywhere: serve the API only instead of panicking in
            // dioxus-server's `serve_dir` (P-126).
            let empty = std::env::temp_dir().join("moonkale-no-client");
            let _ = std::fs::create_dir_all(&empty);
            std::env::set_var("DIOXUS_PUBLIC_PATH", &empty);
            eprintln!(
                "moonkale: no browser client found next to {} — serving the API only \
                 (expected ./public or ../lib/Moonkale/public)",
                exe.display()
            );
        }
    }
}

#[cfg(all(test, feature = "server"))]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn finds_the_client_in_each_packaged_layout() {
        let has = |these: Vec<PathBuf>| move |p: &Path| these.iter().any(|t| t == p);
        // dx's own layout: public next to the binary.
        let exe = Path::new("/opt/moonkale/bin/moonkale-server");
        assert_eq!(
            public_dir(
                exe,
                has(vec![PathBuf::from("/opt/moonkale/bin/public/index.html")])
            ),
            Some(PathBuf::from("/opt/moonkale/bin/public"))
        );
        // A distribution: bin/ and lib/ side by side.
        assert_eq!(
            public_dir(
                exe,
                has(vec![PathBuf::from(
                    "/opt/moonkale/bin/../lib/Moonkale/public/index.html"
                )])
            ),
            Some(PathBuf::from("/opt/moonkale/bin/../lib/Moonkale/public"))
        );
        // The Arch/deb layout, from /usr/bin: the relative candidate is
        // `/usr/bin/../lib/…`, the absolute one `/usr/lib/…`; either is the
        // same directory, and a probe that only knows the canonical path
        // still finds it.
        assert_eq!(
            public_dir(
                Path::new("/usr/bin/moonkale-server"),
                has(vec![PathBuf::from("/usr/lib/Moonkale/public/index.html")])
            ),
            Some(PathBuf::from("/usr/lib/Moonkale/public"))
        );
        assert_eq!(
            public_dir(
                Path::new("/usr/bin/moonkale-server"),
                has(vec![PathBuf::from(
                    "/usr/bin/../lib/Moonkale/public/index.html"
                )])
            ),
            Some(PathBuf::from("/usr/bin/../lib/Moonkale/public"))
        );
        // Nothing anywhere: the caller serves the API only.
        assert_eq!(public_dir(exe, |_| false), None);
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    moonkale_shell::crash::install_web();
    // The server adds the MCP endpoint next to the app's own routes.
    #[cfg(feature = "server")]
    {
        // Standalone server flags (Milestone 11): what an SSH-launched or a
        // hand-started `moonkale-server` is told on its command line.
        //   --port N        listen port (also PORT)
        //   --bind IP       listen address (also IP; loopback unless a token is set)
        //   --root PATH     the folder jail (also MOONKALE_ROOT)
        //   --token-stdin   read the access token from the first line of stdin
        //   --version       print the version and exit
        let mut args = std::env::args().skip(1);
        while let Some(a) = args.next() {
            match a.as_str() {
                "--port" => {
                    if let Some(v) = args.next() {
                        std::env::set_var("PORT", v);
                    }
                }
                "--bind" => {
                    if let Some(v) = args.next() {
                        std::env::set_var("IP", v);
                    }
                }
                "--root" => {
                    if let Some(v) = args.next() {
                        std::env::set_var("MOONKALE_ROOT", v);
                    }
                }
                "--token-stdin" => {
                    let mut line = String::new();
                    let _ = std::io::stdin().read_line(&mut line);
                    let t = line.trim().to_string();
                    if t.is_empty() {
                        eprintln!("moonkale: --token-stdin: no token on stdin");
                        std::process::exit(2);
                    }
                    std::env::set_var("MOONKALE_TOKEN", t);
                }
                "--version" => {
                    println!("moonkale-server {}", moonkale_core::VERSION);
                    return;
                }
                other => {
                    eprintln!("moonkale: unknown argument {other}");
                    std::process::exit(2);
                }
            }
        }
        // Refuse a non-loopback bind without MOONKALE_TOKEN (Milestone 7)
        // or without TLS (Milestone 11).
        // Where the browser client lives (P-126). dioxus-server looks for
        // `public/` next to the executable and *panics* when it is missing,
        // which is what a packaged `moonkale-server` hits: distributions put
        // the binary in `bin/` and its data in `lib/`. Point it at the first
        // layout that exists; `DIOXUS_PUBLIC_PATH` still wins.
        set_public_path();
        moonkale_server::auth::guard_bind();
        fn build_router() -> axum::Router {
            let router = dioxus::server::router(App)
                .route("/mcp", axum::routing::post(moonkale_server::mcp::handler))
                .route(
                    "/api/ext/module/{id}",
                    axum::routing::get(moonkale_server::module_bytes),
                )
                // Source saves still send a whole-text patch. Axum's default
                // 2 MiB body cap rejects the editor's 3 MB acceptance fixture
                // before the source sees it (Dioxus reports a server error).
                .layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024));
            moonkale_server::auth::protect(router)
        }
        if let Some((cert, key)) = moonkale_server::auth::tls_files() {
            serve_tls(cert, key, build_router);
        }
        if !dioxus::cli_config::is_cli_enabled() || !cfg!(debug_assertions) {
            serve_http(build_router);
        }
        dioxus::server::serve(|| async { Ok(build_router()) });
    }
    #[cfg(not(feature = "server"))]
    dioxus::launch(App);
}

/// Standalone / release HTTP server: serve with `ConnectInfo<SocketAddr>` so
/// `/login` rate-limiting and audit logs see the peer's IP (`dioxus::server::serve`
/// uses `into_make_service()` without `ConnectInfo`). Under `dx serve`,
/// `dioxus::server::serve` is kept for its devtools hot-reload loop.
#[cfg(feature = "server")]
fn serve_http(build: fn() -> axum::Router) -> ! {
    dioxus::logger::initialize_default();
    let addr = dioxus::cli_config::fullstack_address_or_localhost();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .unwrap_or_else(|e| {
                eprintln!("moonkale: cannot bind {addr}: {e}");
                std::process::exit(2);
            });
        axum::serve(
            listener,
            build().into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .expect("http server");
    });
    std::process::exit(0)
}

/// HTTPS with the PEM files in `MOONKALE_TLS_CERT`/`MOONKALE_TLS_KEY`
/// (Milestone 11): the same router, served by `axum-server` + rustls on
/// the `IP`/`PORT` address. No hot reload here — this is the deployed path.
#[cfg(feature = "server")]
fn serve_tls(cert: String, key: String, build: fn() -> axum::Router) -> ! {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let addr = dioxus::cli_config::fullstack_address_or_localhost();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async move {
        let config = axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert, &key)
            .await
            .unwrap_or_else(|e| {
                eprintln!("moonkale: TLS: cannot load {cert} / {key}: {e}");
                std::process::exit(2);
            });
        eprintln!("moonkale: serving https://{addr}");
        axum_server::bind_rustls(addr, config)
            .serve(build().into_make_service_with_connect_info::<std::net::SocketAddr>())
            .await
            .expect("https server");
    });
    std::process::exit(0)
}

fn open_remote(path: String, options: moonkale_shell::OpenOptions) -> OpenFolderFuture {
    Box::pin(async move {
        moonkale_server::RemoteSource::open_folder(&path, options.embed)
            .await
            .map(|v| {
                v.into_iter()
                    .map(|s| Arc::new(s) as Arc<dyn Source>)
                    .collect()
            })
    })
}

/// Another tab already opened this source on the server: just wrap its descriptor.
fn attach_remote(descriptor: SourceDescriptor) -> AttachFuture {
    Box::pin(async move {
        Ok(Arc::new(moonkale_server::RemoteSource::from_descriptor(descriptor)) as Arc<dyn Source>)
    })
}

/// Session bus over `BroadcastChannel`: every tab/window of this origin in
/// the same browser hears every message. One eval carries both directions.
struct BroadcastBus {
    eval: dioxus::document::Eval,
}

impl SessionBus for BroadcastBus {
    fn send(&self, msg: SessionMessage) {
        let _ = self.eval.send(msg);
    }
}

fn session(deliver: Callback<SessionMessage>) -> Rc<dyn SessionBus> {
    let eval = document::eval(
        r#"
        const bc = new BroadcastChannel("moonkale-session");
        bc.onmessage = (e) => {
            const text = JSON.stringify({bundle_version:1,message:e.data});
            if (text.length <= 4*1024*1024 && new TextEncoder().encode(text).length <= 4*1024*1024) dioxus.send(text);
        };
        for (;;) { bc.postMessage(await dioxus.recv()); }
        "#,
    );
    let mut rx = eval;
    spawn(async move {
        loop {
            match rx.recv::<String>().await {
                Ok(text) => match SessionMessage::parse_wire(&text) {
                    Ok(msg) => deliver.call(msg),
                    Err(e) => tracing::warn!("session: {e}"),
                },
                // A peer sent something we can't read (version skew): skip it.
                Err(dioxus::document::EvalError::Serialization(e)) => {
                    tracing::warn!("session: bad message: {e}")
                }
                Err(_) => break,
            }
        }
    });
    Rc::new(BroadcastBus { eval })
}

/// Web terminals run on the server (dev-server feature; see moonkale_server::terminal).
fn spawn_terminal(
    cwd: Option<String>,
    cols: u16,
    rows: u16,
) -> moonkale_shell::SpawnTerminalFuture {
    Box::pin(async move {
        moonkale_server::RemoteTerminal::connect(cwd, cols, rows)
            .await
            .map(|t| Box::new(t) as Box<dyn moonkale_shell::TerminalBackend>)
    })
}

/// Language servers run on the server; the client sees a websocket.
fn spawn_lsp(language: String, root: String) -> moonkale_shell::LspTransportFuture {
    Box::pin(async move {
        moonkale_server::RemoteLsp::connect(language, root)
            .await
            .map(|t| Box::new(t) as Box<dyn moonkale_shell::LspTransport>)
    })
}

/// The provider lives on the server; the client talks to `/api/llm`.
#[cfg(target_arch = "wasm32")]
fn llm_provider(settings: moonkale_llm::LlmSettings) -> moonkale_shell::LlmProviderFuture {
    Box::pin(async move {
        moonkale_server::RemoteProvider::connect(settings)
            .await
            .map(|p| std::sync::Arc::new(p) as std::sync::Arc<dyn moonkale_llm::Provider>)
    })
}
#[cfg(not(target_arch = "wasm32"))]
fn llm_provider(_settings: moonkale_llm::LlmSettings) -> moonkale_shell::LlmProviderFuture {
    // Server-side render only: the real provider is connected on the client.
    Box::pin(async move { Err("no provider during server render".into()) })
}

/// User settings live in the browser (`localStorage`); workspace settings
/// go through the folder on the server like any file.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const SETTINGS_KEY: &str = "moonkale.settings";

#[cfg(target_arch = "wasm32")]
fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

fn load_settings() -> moonkale_shell::SettingsFuture<moonkale_shell::SettingsFile> {
    Box::pin(async move {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(s) = local_storage() {
                if let Ok(Some(text)) = s.get_item(SETTINGS_KEY) {
                    return moonkale_shell::SettingsFile::parse(&text);
                }
            }
        }
        Ok(moonkale_shell::SettingsFile::new())
    })
}

fn save_settings(file: moonkale_shell::SettingsFile) -> moonkale_shell::SettingsFuture<()> {
    Box::pin(async move {
        #[cfg(target_arch = "wasm32")]
        {
            let s = local_storage().ok_or("localStorage unavailable")?;
            return s
                .set_item(SETTINGS_KEY, &file.to_json())
                .map_err(|_| "localStorage write failed".to_string());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = file;
            Ok(())
        }
    })
}

/// wasm extensions run on the server; the client lists and calls.
fn join_presence(
    room: String,
    member: moonkale_shell::PresenceMember,
    on_members: Callback<Vec<moonkale_shell::PresenceMember>>,
) -> Rc<dyn moonkale_shell::PresenceLink> {
    Rc::new(moonkale_server::presence::RemotePresence::join(
        room, member, on_members,
    ))
}
fn wasm_list(
    folder: Option<String>,
) -> moonkale_shell::SettingsFuture<Vec<moonkale_ext_host::WasmManifest>> {
    Box::pin(async move {
        moonkale_server::list_wasm_extensions(folder)
            .await
            .map_err(|e| e.to_string())
    })
}
fn wasm_run(
    ext: String,
    command: String,
    args: serde_json::Value,
    granted: Vec<String>,
) -> moonkale_shell::SettingsFuture<String> {
    Box::pin(async move {
        moonkale_server::run_wasm_command(ext, command, args, granted)
            .await
            .map_err(|e| e.to_string())?
    })
}

fn new_window() {
    // A *window*, not a tab: a background tab can never be a drop target.
    document::eval("window.open(location.href, '_blank', 'popup,width=1200,height=800');");
}

#[component]
fn App() -> Element {
    #[cfg(target_arch = "wasm32")]
    use_hook(moonkale_shell::crash::install_web);
    // Safe mode is client-local. Match the server's first tree, then choose
    // the extension catalogue before constructing it in the mounted client.
    let mut mounted = use_signal(|| false);
    rsx! {
        document::Link { rel: "icon", href: FAVICON }
        document::Link { rel: "apple-touch-icon", href: ICON_PNG }
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        if mounted() {
        Frame {
            config: ShellConfig {
                extensions: moonkale_distribution::default_extensions,
                workspace: workspace_config(),
                session,
                new_window: Some(new_window),
            },
            Shell {}
        }
        } else {
            div { onmounted: move |_| mounted.set(true) }
        }
    }
}

/// The source openers of this app: every driver crate's (Milestone 18
/// phase 2). Moves to the `distribution` crate in phase 4.
fn openers() -> &'static moonkale_core::Openers {
    static OPENERS: std::sync::OnceLock<moonkale_core::Openers> = std::sync::OnceLock::new();
    OPENERS.get_or_init(|| {
        moonkale_core::Openers::new(
            [
                moonkale_sources_sql::openers(),
                moonkale_sources_kv::openers(),
                moonkale_sources_graph::openers(),
                moonkale_distribution::source_openers(),
            ]
            .concat(),
        )
    })
}

/// The browser keeps this client's state (ADR-0014) in localStorage, one item
/// per entry: `moonkale.state/<table>/<key as hex>` → the value as hex.
fn state_access() -> Option<moonkale_shell::StateAccess> {
    #[cfg(target_arch = "wasm32")]
    {
        fn hex(b: &[u8]) -> String {
            b.iter().map(|x| format!("{x:02x}")).collect()
        }
        fn unhex(s: &str) -> Vec<u8> {
            (0..s.len() / 2)
                .filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok())
                .collect()
        }
        fn item(table: &str, key: &[u8]) -> String {
            format!("moonkale.state/{table}/{}", hex(key))
        }
        Some(moonkale_shell::StateAccess {
            get: |t, k| {
                Box::pin(async move {
                    let s = local_storage().ok_or("localStorage unavailable")?;
                    Ok(s.get_item(&item(&t, &k)).ok().flatten().map(|v| unhex(&v)))
                })
            },
            scan: |t, p| {
                Box::pin(async move {
                    let s = local_storage().ok_or("localStorage unavailable")?;
                    let head = format!("moonkale.state/{t}/");
                    let want = format!("{head}{}", hex(&p));
                    let n = s.length().unwrap_or(0);
                    let mut out: Vec<(Vec<u8>, Vec<u8>)> = (0..n)
                        .filter_map(|i| s.key(i).ok().flatten())
                        .filter(|k| k.starts_with(&want))
                        .filter_map(|k| {
                            let v = s.get_item(&k).ok().flatten()?;
                            Some((unhex(&k[head.len()..]), unhex(&v)))
                        })
                        .collect();
                    out.sort();
                    Ok(out)
                })
            },
            write: |b| {
                Box::pin(async move {
                    let s = local_storage().ok_or("localStorage unavailable")?;
                    for op in b.ops {
                        match op {
                            moonkale_state::Op::Put { table, key, value } => s
                                .set_item(&item(&table, &key), &hex(&value))
                                .map_err(|_| "localStorage write failed".to_string())?,
                            moonkale_state::Op::Delete { table, key } => {
                                let _ = s.remove_item(&item(&table, &key));
                            }
                        }
                    }
                    Ok(())
                })
            },
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// What this platform gives the workspace (Milestone 18 phase 3c: grouped by
/// what each part needs from the platform).
/// Services the extensions define (Milestone 18 phase 4.2): git runs on the server.
static GIT: moonkale_ext_git::GitRunner = moonkale_ext_git::GitRunner(moonkale_ext_git::remote);
/// The theme files (spec 030).
static THEMES: moonkale_shell::theme::ThemeFiles =
    moonkale_shell::theme::ThemeFiles(moonkale_server::themes::remote_themes);
static EXTERNAL_LINKS: moonkale_code_view::ExternalLinkOpener =
    moonkale_code_view::ExternalLinkOpener(open_external_link);
#[cfg(not(feature = "structural-edits"))]
static SERVICES: [&(dyn std::any::Any + Sync); 3] = [&GIT, &THEMES, &EXTERNAL_LINKS];
#[cfg(feature = "structural-edits")]
static STRUCTURAL: moonkale_server::structural::StructuralPlanner =
    moonkale_server::structural::StructuralPlanner(moonkale_server::structural::remote);
#[cfg(feature = "structural-edits")]
static SERVICES: [&(dyn std::any::Any + Sync); 4] = [&GIT, &THEMES, &EXTERNAL_LINKS, &STRUCTURAL];

fn workspace_config() -> WorkspaceConfig {
    WorkspaceConfig {
        folders: moonkale_shell::FolderAccess {
            open: open_remote,
            pick: None,
            attach: attach_remote,
            reopen_last: false,
            openers: openers(),
        },
        processes: moonkale_shell::Processes {
            terminal: Some(spawn_terminal),
            lsp: Some(spawn_lsp),
            ..Default::default()
        },
        persistence: moonkale_shell::Persistence {
            settings: Some(moonkale_shell::SettingsStore {
                load: load_settings,
                save: save_settings,
            }),
            state: state_access(),
            // Every folder is on the server; so is its entity log (phase 5.10).
            host: Some(moonkale_server::client::host_state()),
            // `localStorage["moonkale.settings"]` already is this browser's store.
            user_settings_in_state: false,
            ..Default::default()
        },
        network: moonkale_shell::Network {
            presence: Some(join_presence),
            agent_sessions: Some(moonkale_server::client::agent_sessions(|| true)),
            ..Default::default()
        },
        runtimes: moonkale_shell::Runtimes {
            typst: Some(moonkale_editor_markdown::remote_typst),
            math: Some(moonkale_editor_markdown::remote_math),
            llm: Some(llm_provider),
            wasm: Some(moonkale_shell::WasmExtensions {
                list: wasm_list,
                run: wasm_run,
            }),
            wasm_module_url: Some(|id| format!("/api/ext/module/{id}")),
        },
        services: &SERVICES,
    }
}

fn open_external_link(url: String) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .ok_or("No browser window")?
            .open_with_url_and_target_and_features(&url, "_blank", "noopener,noreferrer")
            .map(|_| ())
            .map_err(|error| format!("{error:?}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = url;
        Err("External links require the browser client".into())
    }
}
