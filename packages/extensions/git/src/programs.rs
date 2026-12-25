//! Which programs a repository may start (#50).
//!
//! A repository's own `.git/config` can name programs Git then runs: hooks,
//! filters, an `ssh` command, a credential helper. Whoever made the folder
//! wrote that file, so opening the folder must not be enough to run one.
//!
//! - **Looking** (status, diff, log, blame, …) runs none of them.
//! - **What the user asks for** (commit, pull, push, switch, …) runs them as
//!   `git` in a terminal would: the click is the consent.
//! - **On a server without a terminal** ([`Trust::NoPrograms`]) that is
//!   refused too, and hooks stay off, because its clients may write the
//!   files such settings point to.
//!
//! The user's own settings (global, system) are never touched.

use std::path::Path;

/// Who may start programs through a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// The person asking could run them anyway.
    User,
    /// `MOONKALE_TERMINAL=0`: the token is not a shell.
    NoPrograms,
}

#[derive(Clone, Debug)]
pub(crate) struct Guard {
    trust: Trust,
    /// Settings of the repository itself that name a program.
    programs: Vec<String>,
}

tokio::task_local! {
    pub(crate) static GUARD: Guard;
}

/// Applies to every command. `safe.bareRepository`: a folder that merely
/// looks like a repository from inside (no `.git`) is not one. A signature
/// shown in a log would run a program and break the format read here.
const ALWAYS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "-c",
    "safe.bareRepository=explicit",
    "-c",
    "log.showSignature=false",
];

const NO_HOOKS: &[&str] = &["-c", "core.hooksPath=/dev/null"];

fn looks_only(args: &[&str]) -> bool {
    match args.first().copied().unwrap_or_default() {
        "stash" => matches!(args.get(1), Some(&"list" | &"show")),
        "branch" => args.get(1).is_some_and(|a| a.starts_with("--format=")),
        "blame" | "cat-file" | "check-ref-format" | "config" | "diff" | "for-each-ref" | "log"
        | "ls-files" | "reflog" | "remote" | "rev-list" | "rev-parse" | "show" | "show-ref"
        | "status" | "symbolic-ref" => true,
        _ => false,
    }
}

/// `section.sub.section.name` in its three parts; Git lists the first and
/// the last in lower case.
fn parts(key: &str) -> Option<(&str, &str, &str)> {
    let (section, rest) = key.split_once('.')?;
    Some(match rest.rsplit_once('.') {
        Some((sub, name)) => (section, sub, name),
        None => (section, "", rest),
    })
}

fn names_a_program(key: &str) -> bool {
    match parts(key) {
        Some(("core", "", name)) => {
            matches!(
                name,
                "sshcommand" | "gitproxy" | "askpass" | "alternaterefscommand"
            )
        }
        Some(("gpg", _, name)) => matches!(name, "program" | "defaultkeycommand"),
        Some(("diff", "", name)) => name == "external",
        Some(("diff", _, name)) => matches!(name, "command" | "textconv"),
        Some(("filter", _, name)) => matches!(name, "clean" | "smudge" | "process"),
        Some(("merge", _, name)) => name == "driver",
        Some(("credential", _, name)) => name == "helper",
        Some(("remote", _, name)) => matches!(name, "uploadpack" | "receivepack" | "vcs"),
        Some(("protocol", _, name)) => name == "allow",
        Some(("submodule", _, name)) => name == "update",
        Some(("trailer", _, name)) => matches!(name, "command" | "cmd"),
        Some(("hook", _, name)) => name == "command",
        _ => false,
    }
}

/// Reaching another repository may start this one.
fn for_transport(key: &str) -> bool {
    matches!(
        parts(key),
        Some(("core" | "credential" | "remote" | "protocol", _, _))
    )
}

/// The keys of `git config --list --show-scope --name-only -z` that the
/// repository sets itself, with what it includes.
fn of_the_repository(listing: &str) -> Vec<String> {
    let mut fields = listing.split('\0');
    let mut keys = Vec::new();
    while let (Some(scope), Some(key)) = (fields.next(), fields.next()) {
        if matches!(scope, "local" | "worktree") && names_a_program(key) {
            keys.push(key.to_string());
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

impl Guard {
    pub(crate) async fn read(root: &Path, trust: Trust) -> Result<Self, String> {
        let listing = crate::cli::git(
            root,
            &["config", "--list", "--show-scope", "--name-only", "-z"],
        )
        .await?;
        Ok(Self {
            trust,
            programs: of_the_repository(&listing),
        })
    }

    /// The part of the settings `args` runs with that depends on the
    /// repository, or why it does not run.
    fn settings(&self, args: &[&str]) -> Result<Vec<(String, &'static str)>, String> {
        let looks = looks_only(args);
        if !looks && self.trust == Trust::NoPrograms && !self.programs.is_empty() {
            return Err(format!(
                "This server starts no programs (MOONKALE_TERMINAL=0), but the repository's own settings name some: {}",
                self.programs.join(", ")
            ));
        }
        let mut set = Vec::new();
        for key in &self.programs {
            match parts(key) {
                Some(("hook", name, _)) if looks => {
                    set.push((format!("hook.{name}.enabled"), "false"));
                }
                Some(("filter", name, _)) if looks => {
                    for program in ["clean", "smudge", "process"] {
                        set.push((format!("filter.{name}.{program}"), ""));
                    }
                    set.push((format!("filter.{name}.required"), "false"));
                }
                _ => {}
            }
        }
        Ok(set)
    }
}

/// A `git` command for `args`, up to but without them: they follow, as
/// returned. Runs only the programs the current [`GUARD`] lets it.
pub(crate) fn command<'a>(
    root: &Path,
    args: &[&'a str],
) -> Result<(tokio::process::Command, Vec<&'a str>), String> {
    let guard = GUARD.try_with(Clone::clone).ok();
    let looks = looks_only(args);
    let mut command = tokio::process::Command::new("git");
    command.args(crate::cli::RETAIN_HISTORY).args(ALWAYS);
    if looks || guard.as_ref().is_some_and(|g| g.trust == Trust::NoPrograms) {
        command.args(NO_HOOKS);
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true");
    if let Some(guard) = &guard {
        // Through the environment, not `-c`: a filter's name may contain
        // `=`, where `-c` would end the key.
        let settings = guard.settings(args)?;
        if !settings.is_empty() {
            let first: usize = std::env::var("GIT_CONFIG_COUNT")
                .ok()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            for (i, (key, value)) in settings.iter().enumerate() {
                command.env(format!("GIT_CONFIG_KEY_{}", first + i), key);
                command.env(format!("GIT_CONFIG_VALUE_{}", first + i), value);
            }
            command.env("GIT_CONFIG_COUNT", (first + settings.len()).to_string());
        }
        if looks && guard.programs.iter().any(|key| for_transport(key)) {
            // In a partial clone, looking fetches what is missing. (The
            // first is Git 2.45's; the second stops every version.)
            command.env("GIT_NO_LAZY_FETCH", "1");
            command.env("GIT_ALLOW_PROTOCOL", "none");
        }
    }
    command.arg("-C").arg(root);
    let mut args = args.to_vec();
    match args.first() {
        // A submodule has settings of its own, which are not read above:
        // its commit is compared, its files are not looked into.
        Some(&("status" | "diff")) => args.insert(1, "--ignore-submodules=dirty"),
        Some(&"blame") => args.insert(1, "--no-textconv"),
        _ => {}
    }
    Ok((command, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_repositorys_own_programs_count() {
        let listing = "global\0filter.lfs.clean\0local\0filter.a=b.c.clean\0local\0user.name\0worktree\0core.sshcommand\0command\0core.hookspath\0local\0hook.x.command\0";
        let programs = of_the_repository(listing);
        assert_eq!(
            programs,
            ["core.sshcommand", "filter.a=b.c.clean", "hook.x.command"]
        );
        let guard = Guard {
            trust: Trust::NoPrograms,
            programs,
        };
        let set = guard.settings(&["status"]).unwrap();
        assert!(set.contains(&("filter.a=b.c.clean".into(), "")));
        assert!(set.contains(&("filter.a=b.c.required".into(), "false")));
        assert!(set.contains(&("hook.x.enabled".into(), "false")));
        assert!(guard
            .settings(&["commit", "-m", "x"])
            .unwrap_err()
            .contains("core.sshcommand"));
        let user = Guard {
            trust: Trust::User,
            ..guard
        };
        assert_eq!(user.settings(&["commit", "-m", "x"]).unwrap(), []);
    }
}
