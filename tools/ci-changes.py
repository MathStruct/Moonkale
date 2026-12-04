#!/usr/bin/env python3
"""Classify changed files in a push or pull_request for selective CI jobs.

Outputs key=true/false lines to $GITHUB_OUTPUT (or stdout when unset) with zero
third-party GitHub Action dependencies. On `workflow_dispatch`, missing base
commits, or edits to root build/CI manifests, all code scopes run.
"""
import os
import subprocess
import sys

ALL_TRIGGERS = {
    "Cargo.toml",
    "Cargo.lock",
    "clippy.toml",
    ".github/workflows/ci.yml",
    "tools/ci-changes.py",
}

DOC_ONLY_PREFIXES = (
    "markdown/",
    "site/",
    "sophia/vault/",
    "sophia/meta/",
    "sophia/attic/",
    ".obsidian/",
    ".tikz-cache/",
)


def is_doc_only(path: str) -> bool:
    if path in {"README.md", "AGENTS.md", "CLAUDE.md", "LICENSE"}:
        return True
    if path.startswith(DOC_ONLY_PREFIXES):
        return True
    if path.startswith("sophia/") and path.endswith(".md"):
        return True
    return False


def changed_files(base: str, head: str) -> list[str] | None:
    if not base or set(base) == {"0"}:
        # New branch push: diff against origin/master if available, else run all.
        r = subprocess.run(
            ["git", "merge-base", "origin/master", head],
            capture_output=True,
            text=True,
        )
        if r.returncode != 0:
            return None
        base = r.stdout.strip()
    r = subprocess.run(
        ["git", "diff", "--name-only", f"{base}..{head}"],
        capture_output=True,
        text=True,
    )
    if r.returncode != 0:
        return None
    return [line.strip() for line in r.stdout.splitlines() if line.strip()]


def classify(files: list[str] | None) -> dict[str, bool]:
    keys = [
        "any_code",
        "moonkale_rust",
        "sophia_rust",
        "sophia_bridge",
        "js",
        "fuzz",
        "deps",
    ]
    if files is None:
        return {k: True for k in keys}

    code_files = [f for f in files if not is_doc_only(f)]
    if not code_files:
        return {k: False for k in keys}

    if any(f in ALL_TRIGGERS for f in code_files):
        return {k: True for k in keys}

    out = {k: False for k in keys}
    out["any_code"] = True

    for f in code_files:
        # Dependency / lockfile / vendored / security policy gates
        if (
            f.endswith(("Cargo.toml", "Cargo.lock", "package-lock.json", "npm-shrinkwrap.json"))
            or f == "deny.toml"
            or f.startswith("packages/code-view/vendor/")
            or (f.startswith("tools/") and any(w in f for w in ("security", "vendored", "content-id", "npm-audit")))
        ):
            out["deps"] = True

        # JS bundles (KaTeX, CodeMirror, Milkdown, xterm)
        if (
            f.startswith("packages/js/")
            or f in {"packages/ext-api/assets/katex-renderer.js", "packages/code-view/assets/codemirror.js"}
        ):
            out["js"] = True

        # Fuzzing targets & parser crates they cover
        if (
            f.startswith(("fuzz/", "packages/core/", "packages/code-view/", "packages/editors/flow/", "packages/editors/markdown/", "packages/extensions/plot/"))
        ):
            out["fuzz"] = True

        # Shared normaliser crate affects both Moonkale and Sophia
        if f.startswith("packages/services/content-id/"):
            out["moonkale_rust"] = True
            out["sophia_rust"] = True
            out["sophia_bridge"] = True
            continue

        # Moonkale's Sophia adapters
        if f.startswith(("packages/sources/sophia/", "packages/services/index/")):
            out["moonkale_rust"] = True
            out["sophia_bridge"] = True
            continue

        # Sophia crates
        if f.startswith("sophia/crates/"):
            out["sophia_rust"] = True
            if f.startswith((
                "sophia/crates/sophia-hash/",
                "sophia/crates/sophia-store/",
                "sophia/crates/sophia-interface/",
                "sophia/crates/sophialang-core/",
                "sophia/crates/sophialang-syntax/",
            )):
                out["sophia_bridge"] = True
            continue

        # Sophia standalone experiments (Julia/Lean/shell measurement scripts)
        if f.startswith("sophia/experiments/") or f.startswith("sophia/flake"):
            continue

        # Everything else in packages/, tools/, packaging/, assets/ is Moonkale
        if not f.startswith("packages/js/"):
            out["moonkale_rust"] = True

    return out


def main() -> int:
    event = os.environ.get("GITHUB_EVENT_NAME", "")
    if event == "workflow_dispatch":
        flags = classify(None)
    elif "--files" in sys.argv:
        idx = sys.argv.index("--files")
        flags = classify(sys.argv[idx + 1 :])
    else:
        base = os.environ.get("CI_BASE_SHA", "")
        head = os.environ.get("CI_HEAD_SHA", "HEAD")
        flags = classify(changed_files(base, head))

    lines = [f"{k}={'true' if v else 'false'}" for k, v in flags.items()]
    out_path = os.environ.get("GITHUB_OUTPUT")
    if out_path:
        with open(out_path, "a", encoding="utf-8") as fh:
            for line in lines:
                fh.write(line + "\n")
    for line in lines:
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
