//! Git's server half (Milestone 18 phase 4.3; was `moonkale_server::git_run`): the web
//! client — and a desktop connected to a server — sends a request for the
//! folder it has open; the server runs the `git` CLI inside the jail.
//!
//! This is also the spike of phase 4.3: a server function defined in an
//! extension crate is registered by Dioxus when the crate is linked into the
//! server binary (with this crate's `server` feature on), with no line in
//! `api`.

use crate::types::{GitRequest, GitResponse};
use dioxus::prelude::*;

#[post("/api/git")]
pub async fn git_run(
    root: String,
    req: GitRequest,
) -> Result<Result<GitResponse, String>, ServerFnError> {
    let dir = match moonkale_server_host::jail_dir(Some(&root)) {
        Ok(d) => d,
        Err(e) => return Ok(Err(e.to_string())),
    };
    // A jailed subdirectory must not grant access to a repository above the jail.
    let paths = match crate::cli::git(
        std::path::Path::new(&dir),
        &[
            "rev-parse",
            "--show-toplevel",
            "--absolute-git-dir",
            "--path-format=absolute",
            "--git-common-dir",
        ],
    )
    .await
    {
        Ok(top) => top,
        Err(e) => return Ok(Err(e)),
    };
    // A .git file / linked worktree must not redirect ref writes to another
    // repository outside the jail, even when its worktree is inside it.
    let paths: Vec<_> = paths.lines().collect();
    if paths.len() != 3
        || paths
            .iter()
            .any(|p| moonkale_server_host::jail_dir(Some(p)).is_err())
    {
        return Ok(Err(
            "Repository root or Git metadata is outside MOONKALE_ROOT".into(),
        ));
    }
    let trust = if moonkale_server_host::terminal_off() {
        crate::programs::Trust::NoPrograms
    } else {
        crate::programs::Trust::User
    };
    Ok(crate::cli::run_trusting(std::path::Path::new(&dir), req, trust).await)
}

/// A [`crate::GitRunner`] over [`git_run`]: git where the folder is on a
/// server (the web client; a desktop or phone connected to one).
pub fn remote(root: String, req: GitRequest) -> moonkale_ext_api::SettingsFuture<GitResponse> {
    Box::pin(async move {
        match git_run(root, req).await {
            Ok(r) => r,
            Err(e) => Err(e.to_string()),
        }
    })
}
