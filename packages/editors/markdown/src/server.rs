//! Markdown's server half (Milestone 18 phase 4.3; was `moonkale_server::compile_typst`):
//! the Typst preview compiles on the server for the web client and for a
//! desktop connected to one. Feature `server` brings the compiler; without
//! it this is the client stub plus [`remote_typst`].

use dioxus::prelude::*;
use moonkale_ext_api::MathSource;

/// Compile a Typst document on the server. `root` must be inside
/// `MOONKALE_ROOT`; `main_rel` is `/`-rooted relative to it.
#[post("/api/typst/compile")]
pub async fn compile_typst(
    root: String,
    main_rel: String,
    text: String,
) -> Result<Result<Vec<String>, Vec<String>>, ServerFnError> {
    let root = moonkale_server_host::jail_dir(Some(&root)).map_err(ServerFnError::new)?;
    let out = moonkale_typst::compile_bounded(root.into(), main_rel, text).await;
    Ok(out.map_err(|d| {
        d.into_iter()
            .map(|d| match d.hint {
                Some(h) => format!("{} (hint: {h})", d.message),
                None => d.message,
            })
            .collect()
    }))
}

/// A `CompileTypst` over [`compile_typst`]: the platform's Typst where the
/// folder is on a server.
pub fn remote_typst(
    root: String,
    main_rel: String,
    text: String,
) -> moonkale_ext_api::CompileTypstFuture {
    Box::pin(async move {
        compile_typst(root, main_rel, text)
            .await
            .unwrap_or_else(|e| Err(vec![e.to_string()]))
    })
}

/// Compile Typst formulas on the server: several per request, capped, cached
/// and bounded (`moonkale_typst::math`). No file is read: the folder's preamble
/// comes as text.
#[post("/api/typst/math")]
pub async fn compile_math(
    formulas: Vec<MathSource>,
    preamble: String,
) -> Result<Vec<Result<String, String>>, ServerFnError> {
    let formulas = formulas.into_iter().map(|f| (f.tex, f.display)).collect();
    moonkale_typst::math::compile_math(preamble, formulas)
        .await
        .map_err(ServerFnError::new)
}

/// A `CompileMath` over [`compile_math`].
pub fn remote_math(
    formulas: Vec<MathSource>,
    preamble: String,
) -> moonkale_ext_api::CompileMathFuture {
    Box::pin(async move {
        compile_math(formulas, preamble)
            .await
            .map_err(|e| e.to_string())
    })
}
