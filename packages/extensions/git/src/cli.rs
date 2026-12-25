//! Runs the `git` binary for one repository (feature `cli`). Every
//! command is confined to `root` (`-C`); paths are checked against `..`.

use crate::programs::{Guard, Trust, GUARD};
use crate::types::{parse_log, parse_status, GitRequest, GitResponse, LOG_FORMAT};
use std::path::Path;

/// Retain recovery history even if repository configuration enables maintenance.
pub(super) const RETAIN_HISTORY: &[&str] = &[
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "fetch.prune=false",
    "-c",
    "fetch.pruneTags=false",
];

pub(super) async fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let (mut command, args) = crate::programs::command(root, args)?;
    // Git 2.56 stash uses internal pathspec magic when cleaning untracked
    // files. Literal mode breaks that cleanup (P-237). Typed stash requests
    // accept no client pathspecs, so leave Git's internal mode intact.
    if args.first() != Some(&"stash") {
        command.arg("--literal-pathspecs");
    }
    let out = command
        .args(args)
        .output()
        .await
        .map_err(|e| format!("cannot run git: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        Err(if err.is_empty() { stdout } else { err })
    }
}

pub(super) fn check_path(p: &str) -> Result<&str, String> {
    if p.is_empty()
        || Path::new(p).is_absolute()
        || p.contains(':')
        || p.contains('\0')
        || p.split(['/', '\\'])
            .any(|s| s == ".." || s.eq_ignore_ascii_case(".git"))
    {
        return Err(format!("bad path {p:?}"));
    }
    Ok(p)
}

/// The exact normal-direction diff used by display and stale-selection checks.
pub(super) async fn diff_text(root: &Path, path: &str, staged: bool) -> Result<String, String> {
    let path = check_path(path)?;
    let out = if staged {
        git(
            root,
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--no-color",
                "--",
                path,
            ],
        )
        .await?
    } else {
        // Untracked files have no diff: show them as all-added.
        let d = git(
            root,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--no-color",
                "--",
                path,
            ],
        )
        .await?;
        if d.is_empty()
            && git(root, &["ls-files", "--error-unmatch", "--", path])
                .await
                .is_err()
        {
            // `--no-index` exits 1 when there are differences, so the
            // diff arrives on the error side.
            match git(
                root,
                &[
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--no-index",
                    "--",
                    "/dev/null",
                    path,
                ],
            )
            .await
            {
                Ok(d) => d,
                Err(e) if e.starts_with("diff ") => e,
                Err(e) => return Err(e),
            }
        } else {
            d
        }
    };
    Ok(out)
}

/// Run one request in `root`. A missing repository or binary comes back as
/// [`GitResponse::Unavailable`] rather than an error.
pub async fn run(root: &Path, req: GitRequest) -> Result<GitResponse, String> {
    run_trusting(root, req, Trust::User).await
}

/// [`run`] for someone who may not start programs through the repository's
/// own settings and hooks (#50).
pub async fn run_trusting(
    root: &Path,
    req: GitRequest,
    trust: Trust,
) -> Result<GitResponse, String> {
    if !root.join(".git").exists() {
        // Sub-directories of a repository are fine too: ask git.
        match git(root, &["rev-parse", "--show-toplevel"]).await {
            Ok(_) => {}
            Err(e) => {
                return Ok(GitResponse::Unavailable(
                    if e.contains("not a git repository") {
                        "Not a git repository".into()
                    } else {
                        e
                    },
                ))
            }
        }
    }
    let repository = git(root, &["rev-parse", "--show-toplevel"]).await?;
    let repository = std::path::PathBuf::from(repository.trim());
    let root = repository.as_path();
    if matches!(req, GitRequest::Progress) {
        return Ok(GitResponse::Diff(crate::sync::progress(root)));
    }
    // Serialize mutations and observations of each repository within this process.
    // Linked worktrees share refs and the stash stack. Lock their common
    // directory, rather than each worktree's private metadata directory.
    let repo_key = git(
        root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .await?;
    let lock = crate::sync::repo_lock(repo_key.trim());
    let _guard = lock.lock().await;
    let guard = Guard::read(root, trust).await?;
    GUARD.scope(guard, answer(root, req)).await
}

async fn answer(root: &Path, req: GitRequest) -> Result<GitResponse, String> {
    match req {
        GitRequest::EverydayState => crate::everyday::state(root)
            .await
            .map(GitResponse::EverydayState),
        GitRequest::Everyday { action, expected } => {
            crate::everyday::execute(root, action, expected).await
        }
        GitRequest::Compare { left, right } => crate::everyday::compare(root, &left, &right).await,
        GitRequest::StashShow { oid } => crate::everyday::stash_show(root, &oid).await,
        GitRequest::Blame { path, commit } => {
            crate::everyday::blame(root, &path, commit.as_deref()).await
        }
        GitRequest::StageSelection {
            path,
            staged,
            expected,
            lines,
        } => crate::everyday::stage(root, &path, staged, &expected, &lines).await,
        GitRequest::Progress => unreachable!(),
        GitRequest::Sync { action, expected } => crate::sync::sync(root, action, expected).await,
        GitRequest::Conflicts => crate::sync::conflicts(root).await,
        GitRequest::Resolve { file, result } => {
            crate::sync::resolve(root, file, Some(result)).await
        }
        GitRequest::ResolveDeletion { file } => crate::sync::resolve(root, file, None).await,
        GitRequest::Continue => crate::sync::finish(root, false).await,
        GitRequest::Abort => crate::sync::finish(root, true).await,
        GitRequest::Status => {
            let out = git(
                root,
                &[
                    "status",
                    "--porcelain=v2",
                    "--branch",
                    "-z",
                    "--untracked-files=all",
                ],
            )
            .await?;
            Ok(parse_status(&out))
        }
        GitRequest::Diff { path, staged } => {
            diff_text(root, &path, staged).await.map(GitResponse::Diff)
        }
        GitRequest::Stage { paths } => {
            let mut args = vec!["add", "-A", "--"];
            for p in &paths {
                args.push(check_path(p)?);
            }
            git(root, &args).await?;
            Ok(GitResponse::Done(format!("staged {}", paths.len())))
        }
        GitRequest::Unstage { paths } => {
            let mut args = vec!["restore", "--staged", "--"];
            for p in &paths {
                args.push(check_path(p)?);
            }
            git(root, &args).await?;
            Ok(GitResponse::Done(format!("unstaged {}", paths.len())))
        }
        GitRequest::Discard { path } => {
            let path = check_path(&path)?;
            if git(root, &["ls-files", "--error-unmatch", "--", path])
                .await
                .is_ok()
            {
                git(root, &["restore", "--worktree", "--", path]).await?;
            } else {
                git(root, &["clean", "-f", "--", path]).await?;
            }
            Ok(GitResponse::Done(format!("discarded {path}")))
        }
        GitRequest::Commit { message } => {
            if message.trim().is_empty() {
                return Err("a commit needs a message".into());
            }
            let out = git(root, &["commit", "-m", &message]).await?;
            Ok(GitResponse::Done(
                out.lines().next().unwrap_or("committed").to_string(),
            ))
        }
        GitRequest::Log { limit } => {
            let n = limit.clamp(1, 500).to_string();
            let format = format!("--format={LOG_FORMAT}");
            let out = git(root, &["log", "-n", &n, &format, "--name-only"]).await?;
            Ok(GitResponse::Log(parse_log(&out)))
        }
        GitRequest::Branches => {
            let out = git(root, &["branch", "--format=%(HEAD)%(refname:short)"]).await?;
            let mut current = None;
            let mut list = Vec::new();
            for line in out.lines() {
                let (head, name) = line.split_at(1);
                if head == "*" {
                    current = Some(name.to_string());
                }
                list.push(name.to_string());
            }
            Ok(GitResponse::Branches { current, list })
        }
        GitRequest::Checkout { branch } => {
            crate::everyday::local_branch(root, &branch).await?;
            if !git(root, &["status", "--porcelain=v2", "-z"])
                .await?
                .is_empty()
            {
                return Err(
                    "Working tree has changes; use Branches to review and stash before switching"
                        .into(),
                );
            }
            let out = git(
                root,
                &["switch", "--no-guess", "--no-overwrite-ignore", &branch],
            )
            .await?;
            Ok(GitResponse::Done(
                out.lines().next().unwrap_or("switched").to_string(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let sh = |args: &[&str]| {
            let st = Command::new("git")
                .arg("-C")
                .arg(p)
                .args(args)
                .env("GIT_AUTHOR_NAME", "T")
                .env("GIT_AUTHOR_EMAIL", "t@x")
                .env("GIT_COMMITTER_NAME", "T")
                .env("GIT_COMMITTER_EMAIL", "t@x")
                .status()
                .unwrap();
            assert!(st.success(), "git {args:?}");
        };
        sh(&["init", "-q", "-b", "main"]);
        std::fs::write(p.join("README.md"), "one\n").unwrap();
        sh(&["add", "README.md"]);
        sh(&[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@x",
            "commit",
            "-q",
            "-m",
            "first",
        ]);
        dir
    }

    #[tokio::test]
    async fn status_stage_commit_log_round_trip() {
        let dir = repo();
        let p = dir.path();
        std::fs::write(p.join("README.md"), "one\ntwo\n").unwrap();
        std::fs::write(p.join("new.txt"), "n\n").unwrap();
        let GitResponse::Status {
            branch, entries, ..
        } = run(p, GitRequest::Status).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(branch.as_deref(), Some("main"));
        assert_eq!(entries.len(), 2);
        let GitResponse::Diff(d) = run(
            p,
            GitRequest::Diff {
                path: "README.md".into(),
                staged: false,
            },
        )
        .await
        .unwrap() else {
            panic!()
        };
        assert!(d.contains("+two"));
        let GitResponse::Diff(u) = run(
            p,
            GitRequest::Diff {
                path: "new.txt".into(),
                staged: false,
            },
        )
        .await
        .unwrap() else {
            panic!()
        };
        assert!(u.contains("+n"), "{u}");
        run(
            p,
            GitRequest::Stage {
                paths: vec!["README.md".into(), "new.txt".into()],
            },
        )
        .await
        .unwrap();
        let GitResponse::Status { entries, .. } = run(p, GitRequest::Status).await.unwrap() else {
            panic!()
        };
        assert!(entries.iter().all(|e| e.staged()));
        run(
            p,
            GitRequest::Unstage {
                paths: vec!["new.txt".into()],
            },
        )
        .await
        .unwrap();
        // Commit needs an identity: set it in the repo config.
        Command::new("git")
            .arg("-C")
            .arg(p)
            .args(["config", "user.name", "T"])
            .status()
            .unwrap();
        Command::new("git")
            .arg("-C")
            .arg(p)
            .args(["config", "user.email", "t@x"])
            .status()
            .unwrap();
        run(
            p,
            GitRequest::Commit {
                message: "second".into(),
            },
        )
        .await
        .unwrap();
        let GitResponse::Log(log) = run(p, GitRequest::Log { limit: 10 }).await.unwrap() else {
            panic!()
        };
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].subject, "second");
        assert_eq!(log[0].files, vec!["README.md"]);
        assert_eq!(log[0].parents, vec![log[1].hash.clone()]);
        run(
            p,
            GitRequest::Discard {
                path: "new.txt".into(),
            },
        )
        .await
        .unwrap();
        assert!(!p.join("new.txt").exists());
        assert!(run(
            p,
            GitRequest::Diff {
                path: "../x".into(),
                staged: false
            }
        )
        .await
        .is_err());
        let GitResponse::Branches { current, .. } = run(p, GitRequest::Branches).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(current.as_deref(), Some("main"));
    }

    /// #50: a repository whose settings name programs. Each leaves a file
    /// with its name in `ran`.
    #[cfg(unix)]
    struct Hostile {
        dir: tempfile::TempDir,
        ran: tempfile::TempDir,
        tool: std::path::PathBuf,
    }

    #[cfg(unix)]
    impl Hostile {
        fn new() -> Self {
            use std::os::unix::fs::PermissionsExt;
            let ran = tempfile::tempdir().unwrap();
            let tool = ran.path().join("tool");
            std::fs::create_dir(ran.path().join("ran")).unwrap();
            // Also a `gpg` that signs and verifies anything.
            std::fs::write(
                &tool,
                format!(
                    "#!/bin/sh\ntouch '{}'/\"${{1#--}}\"\ncase \"$*\" in *-bsau*)\n  cat >/dev/null; echo '[GNUPG:] SIG_CREATED ' >&2\n  printf -- '-----BEGIN PGP SIGNATURE-----\\nx\\n-----END PGP SIGNATURE-----\\n';;\n*) cat 2>/dev/null;; esac\n",
                    ran.path().join("ran").display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&tool, PermissionsExt::from_mode(0o755)).unwrap();
            let hostile = Self {
                dir: repo(),
                ran,
                tool,
            };
            let p = hostile.dir.path();
            std::fs::write(p.join(".gitattributes"), "*.md filter=a=b diff=evil\n").unwrap();
            hostile.git(&["config", "user.name", "T"]);
            hostile.git(&["config", "user.email", "t@x"]);
            hostile.git(&["add", ".gitattributes"]);
            hostile.git(&["config", "gpg.format", "openpgp"]);
            hostile.git(&["config", "commit.gpgSign", "false"]);
            hostile.git(&["config", "gpg.program", hostile.tool.to_str().unwrap()]);
            hostile.git(&["commit", "-q", "-S", "-m", "signed"]);
            hostile
        }

        fn git(&self, args: &[&str]) {
            self.git_in(self.dir.path(), args);
        }

        fn git_in(&self, dir: &Path, args: &[&str]) {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        fn arm(&self, dir: &Path) {
            let tool = self.tool.display();
            self.git_in(
                dir,
                &["config", "core.fsmonitor", &format!("{tool} fsmonitor")],
            );
            self.git_in(dir, &["config", "log.showSignature", "true"]);
            self.git_in(dir, &["config", "diff.external", &format!("{tool} ext")]);
            self.git_in(
                dir,
                &["config", "diff.evil.textconv", &format!("{tool} textconv")],
            );
            for name in ["clean", "smudge"] {
                self.git_in(
                    dir,
                    &[
                        "config",
                        &format!("filter.a=b.{name}"),
                        &format!("{tool} {name}"),
                    ],
                );
            }
            self.git_in(dir, &["config", "filter.a=b.required", "true"]);
        }

        fn hook(&self, name: &str) {
            use std::os::unix::fs::PermissionsExt;
            let path = self.dir.path().join(".git/hooks").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                &path,
                format!("#!/bin/sh\n'{}' {name}\n", self.tool.display()),
            )
            .unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        }

        /// The programs that ran since the last call.
        fn ran(&self) -> Vec<String> {
            let dir = self.ran.path().join("ran");
            let mut names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            std::fs::remove_dir_all(&dir).unwrap();
            std::fs::create_dir(&dir).unwrap();
            names
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn looking_at_a_repository_runs_none_of_its_programs() {
        let hostile = Hostile::new();
        let p = hostile.dir.path();
        // A submodule, with settings of its own.
        let other = repo();
        std::fs::write(other.path().join(".gitattributes"), "*.md filter=a=b\n").unwrap();
        hostile.git(&[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            other.path().to_str().unwrap(),
            "sub",
        ]);
        std::fs::write(p.join("sub/.gitattributes"), "*.md filter=a=b\n").unwrap();
        std::fs::write(p.join("sub/README.md"), "changed\n").unwrap();
        hostile.arm(p);
        hostile.arm(&p.join("sub"));
        hostile.hook("post-index-change");
        let touch = || std::fs::write(p.join("README.md"), "one\ntwo\n").unwrap();

        // Git alone runs them, so the fixture is not empty.
        touch();
        hostile.ran();
        for args in [
            &["status"][..],
            &["diff"],
            &["blame", "README.md"],
            &["log"],
        ] {
            Command::new("git")
                .arg("-C")
                .arg(p)
                .args(args)
                .output()
                .unwrap();
        }
        let ran = hostile.ran();
        for name in ["clean", "ext", "fsmonitor", "post-index-change", "textconv"] {
            assert!(ran.iter().any(|r| r == name), "{name} not in {ran:?}");
        }
        assert!(
            ran.iter()
                .any(|r| r.contains("keyid") || r.contains("status-fd")),
            "{ran:?}"
        );

        for trust in [Trust::User, Trust::NoPrograms] {
            for req in [
                GitRequest::Status,
                GitRequest::Diff {
                    path: "README.md".into(),
                    staged: false,
                },
                GitRequest::Diff {
                    path: "README.md".into(),
                    staged: true,
                },
                GitRequest::Log { limit: 10 },
                GitRequest::Branches,
                GitRequest::Conflicts,
                GitRequest::EverydayState,
                GitRequest::Blame {
                    path: "README.md".into(),
                    commit: None,
                },
                GitRequest::Compare {
                    left: "main".into(),
                    right: "main".into(),
                },
            ] {
                touch();
                let name = format!("{req:?}");
                run_trusting(p, req, trust)
                    .await
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(hostile.ran(), [""; 0], "{name}");
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn without_a_terminal_a_commit_runs_no_program() {
        let hostile = Hostile::new();
        let p = hostile.dir.path();
        hostile.hook("pre-commit");
        let commit = |trust| {
            std::fs::write(p.join("a.txt"), format!("{trust:?}\n")).unwrap();
            async move {
                let stage = GitRequest::Stage {
                    paths: vec!["a.txt".into()],
                };
                run_trusting(p, stage, trust).await?;
                let commit = GitRequest::Commit {
                    message: "more".into(),
                };
                run_trusting(p, commit, trust).await
            }
        };
        hostile.ran();

        // The repository's settings name a program: refused, and it says which.
        let e = commit(Trust::NoPrograms).await.unwrap_err();
        assert!(e.contains("gpg.program"), "{e}");
        assert_eq!(hostile.ran(), [""; 0]);

        // Without one the commit goes through, and the hook stays off.
        hostile.git(&["config", "--unset", "gpg.program"]);
        commit(Trust::NoPrograms).await.unwrap();
        assert_eq!(hostile.ran(), [""; 0]);

        // Someone who has a shell anyway gets what `git commit` does.
        commit(Trust::User).await.unwrap();
        assert_eq!(hostile.ran(), ["pre-commit"]);
    }

    /// A folder that looks like a repository from inside, without `.git`.
    #[tokio::test]
    async fn an_embedded_bare_repository_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("notes");
        let ok = Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&p)
            .status()
            .unwrap();
        assert!(ok.success());
        for (key, value) in [("core.bare", "false"), ("core.worktree", "..")] {
            Command::new("git")
                .args(["config", "--file"])
                .arg(p.join("config"))
                .args([key, value])
                .status()
                .unwrap();
        }
        let r = run(&p, GitRequest::Status).await;
        assert!(
            !matches!(r, Ok(GitResponse::Status { .. })),
            "opened: {r:?}"
        );
    }

    #[tokio::test]
    async fn not_a_repository_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        // A temp dir under /tmp is not inside a repository.
        match run(dir.path(), GitRequest::Status).await.unwrap() {
            GitResponse::Unavailable(_) => {}
            other => panic!("{other:?}"),
        }
    }
}
