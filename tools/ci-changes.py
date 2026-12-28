#!/usr/bin/env python3
"""Decide which CI jobs a commit needs, from the files it changes.

Called by the `changes` job of .github/workflows/ci.yml; writes key=value lines to
$GITHUB_OUTPUT. Try it on any set of paths:

    tools/ci-changes.py --files packages/desktop/src/main.rs

What a commit is compared with (`find_base`): the newest commit it contains that has a
*green* run (advisory jobs don't count), on any branch. So `master` does not repeat what
was green on `dev`, and what failed or was cancelled is tested again, also when the
branch left `master` while that was red. This needs merge commits: a squashed commit does
not contain the one that was tested. When nothing can be compared, everything runs. An
unknown path at the repository root also runs everything.

tools/test-ci-changes.py checks the path lists below against the crates'
Cargo.toml files, so a new dependency that makes one wrong fails the lint job.
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
E2E_DIR = "packages/web/tests/e2e/"
E2E = json.loads((ROOT / E2E_DIR / "ci.json").read_text(encoding="utf-8"))
GROUPS = [g["name"] for g in E2E]

JOBS = ["lint", "test", "sophia", "portable", "js", "fuzz", "deps", "julia"]

# These can change any job's result.
EVERYTHING = ("Cargo.toml", "Cargo.lock", "clippy.toml", ".cargo/",
              ".github/workflows/ci.yml", ".github/actions/")

# No job of ci.yml reads these. The website and the front matter have deploy.yml.
NOTHING = ("markdown/", "site/", "sophia/vault/", "sophia/meta/", "sophia/attic/",
           "sophia/experiments/", "sophia/flake.", ".obsidian/", ".tikz-cache/", ".github/",
           "assets/", "packaging/", "flake.nix", "flake.lock", ".gitignore", ".gitattributes",
           "sophia/.gitignore", "LICENSE", "sophia/LICENSE", "tools/headless")

# Crates outside the web build: no browser suite can notice them.
NO_BROWSER = ("packages/desktop/", "packages/mobile/", "packages/graph-render/",
              "packages/services/remote/", "packages/extensions/wordcount/")
# Crates the Windows and macOS jobs neither test nor build.
NO_PORTABLE = ("packages/desktop/", "packages/mobile/", "packages/graph-render/",
               "packages/extensions/wordcount/", "packages/web/")
# Sources the fuzz crate compiles (fuzz/Cargo.toml, fuzz/src/lib.rs).
FUZZED = ("fuzz/", "packages/core/", "packages/state/", "packages/graph-render/",
          "packages/ext-api/src/", "packages/math/", "packages/code-view/", "packages/extensions/git/src/",
          "packages/extensions/plot/src/", "packages/services/learning/")
# Sophia crates that Moonkale's own crates link.
SOPHIA_LINKED = tuple(f"sophia/crates/{c}/" for c in (
    "sophia-hash", "sophia-store", "sophia-datalog", "sophia-query", "sophia-interface", "sophialang-core", "sophialang-syntax"))
# Moonkale crates that link Sophia; the `sophia` job tests them against it.
SOPHIA_ADAPTERS = ("packages/sources/sophia/", "packages/services/index/",
                   "packages/services/graph-query/")
# Moonkale crates that Sophia's crates link.
SOPHIA_USES = ("packages/services/content-id/",)
# Bundles that the `js` job rebuilds and compares.
BUNDLES = ("packages/ext-api/assets/katex-renderer.js", "packages/code-view/assets/codemirror.js")


def is_doc(path: str) -> bool:
    """Markdown that no build or test reads: not a fixture, a corpus or vendored source."""
    if not path.endswith(".md"):
        return False
    if path.startswith(("sophia/", "julia/")) or "/" not in path or path == E2E_DIR + "README.md":
        return True
    return path.startswith("packages/") and not re.search(r"/(tests|vendor|golden|fixtures)/", path)


def e2e_groups(path: str) -> set[str]:
    """The browser jobs that a file of the suites' own directory concerns."""
    name = path[len(E2E_DIR):]
    if name.endswith(".mjs"):
        suite = name[:-4]
        listed = {g["name"] for g in E2E if suite in g["suites"].split()}
        if listed:
            return listed
        runner = (ROOT / E2E_DIR / "run-all.sh").read_text(encoding="utf-8")
        if suite in re.search(r'^ALL="([^"]*)"', runner, re.M)[1].split():
            return set()  # a suite that CI doesn't run
    return set(GROUPS)  # a shared helper, the fixture, the server script


def classify(files: list[str] | None) -> tuple[set[str], set[str]]:
    """The jobs and the browser groups that these files need; None = everything."""
    if files is None:
        return set(JOBS), set(GROUPS)
    jobs: set[str] = set()
    groups: set[str] = set()
    for f in files:
        if f.startswith(EVERYTHING):
            return set(JOBS), set(GROUPS)
        if is_doc(f) or f.startswith(NOTHING):
            continue
        jobs.add("lint")
        if f.startswith(FUZZED):
            jobs.add("fuzz")
        if (f.endswith(("Cargo.toml", "Cargo.lock", "package.json", "package-lock.json", "npm-shrinkwrap.json"))
                or f == "deny.toml" or f == "tools/vendored-assets.json" or "/vendor/" in f or f in BUNDLES
                or (f.startswith("tools/") and any(w in f for w in ("security", "vendored", "content-id", "npm-audit")))):
            jobs.add("deps")
        if f.startswith("packages/js/") or f in BUNDLES:
            jobs.add("js")

        if f.startswith(E2E_DIR):
            groups |= e2e_groups(f)
        elif f.startswith(("tools/", "packages/js/", "packages/web/tests/")) or f == "deny.toml":
            pass  # covered above; the app uses the committed bundles, not packages/js
        elif f.startswith("fuzz/"):
            if f.startswith("fuzz/corpus/"):
                jobs.add("test")  # unit tests include some of these inputs
        elif f.startswith("julia/"):
            jobs.add("julia")  # Moonkale.jl's own tests
            if not f.startswith("julia/Moonkale.jl/"):  # the Rust crate
                jobs.add("test")
                groups |= set(GROUPS)
        elif f.startswith("sophia/lang/"):
            jobs.add("sophia")  # a test of sophia-build builds it
        elif f.startswith("sophia/crates/"):
            jobs.add("sophia")
            if f.startswith(SOPHIA_LINKED):
                jobs.add("portable")
                groups.add("sophia")
        elif f.startswith("packages/"):
            jobs.add("test")
            if not f.startswith(NO_PORTABLE):
                jobs.add("portable")
            if not f.startswith(NO_BROWSER):
                groups |= set(GROUPS)
            if f.startswith(SOPHIA_ADAPTERS + SOPHIA_USES):
                jobs.add("sophia")
        else:
            return set(JOBS), set(GROUPS)
    return jobs, groups


def git(*args: str) -> str | None:
    r = subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True)
    return r.stdout.strip() if r.returncode == 0 else None


def is_ancestor(a: str, b: str) -> bool:
    return git("merge-base", "--is-ancestor", a, b) is not None


def api(path: str, jq: str, **query: str) -> list[str]:
    """Lines of a GitHub API answer; empty when there is none."""
    args = [a for k, v in query.items() for a in ("-f", f"{k}={v}")]
    r = subprocess.run(
        ["gh", "api", "-X", "GET", f"repos/{os.environ.get('GITHUB_REPOSITORY', '')}/actions/{path}", *args, "--jq", jq],
        capture_output=True, text=True)
    if r.returncode != 0:
        print(f"no answer for {path}: {r.stderr.strip()}", file=sys.stderr)
        return []
    return r.stdout.splitlines()


def finished_runs() -> list[list[str]]:
    """[commit, conclusion, run id] of the CI runs of this repository's branches, newest first."""
    # Not `pull_request`: such a run tested a merge, not the commit it is listed under.
    lines = api("workflows/ci.yml/runs",
                '.workflow_runs[] | select(.event == "push" or .event == "workflow_dispatch")'
                ' | "\\(.head_sha) \\(.conclusion) \\(.id)"', status="completed", per_page="100")
    return [line.split() for line in lines]


def jobs_green(jobs: list[tuple[str, str]]) -> bool:
    """Whether every job that counts passed, or was skipped as not needed. A cancelled
    advisory job (macOS, when GitHub has no runner) makes GitHub fail the whole run."""
    counted = [c for name, c in jobs if "(advisory)" not in name]
    return "success" in counted and all(c in ("success", "skipped") for c in counted)


def is_green(conclusion: str, run: str) -> bool:
    if conclusion != "failure":
        return conclusion == "success"
    lines = api(f"runs/{run}/jobs", '.jobs[] | "\\(.conclusion) \\(.name)"', per_page="100")
    return jobs_green([(name, c) for c, _, name in (line.partition(" ") for line in lines)])


def find_base(head: str, runs: list[list[str]]) -> str | None:
    """The newest commit that `head` contains and whose result still holds."""
    for sha, conclusion, run in runs:
        if is_ancestor(sha, head) and is_green(conclusion, run):
            return sha
    return None


def changed_files(base: str | None, head: str) -> list[str] | None:
    if not base:
        return None
    # -z: git quotes names such as "é.rs" otherwise. --no-renames: a move also touches the old path.
    out = git("diff", "--name-only", "--no-renames", "-z", base, head)
    return None if out is None else [f for f in out.split("\0") if f]


def main() -> int:
    if "--files" in sys.argv:
        files = sys.argv[sys.argv.index("--files") + 1:]
    elif os.environ.get("SCOPE") == "everything":
        files = None
    else:
        base = find_base("HEAD", finished_runs())
        print(f"compared with {base}")
        files = changed_files(base, "HEAD")

    jobs, groups = classify(files)
    lines = [f"{j}={'true' if j in jobs else 'false'}" for j in JOBS]
    lines.append("e2e=" + json.dumps([g for g in E2E if g["name"] in groups]))
    if out := os.environ.get("GITHUB_OUTPUT"):
        with open(out, "a", encoding="utf-8") as fh:
            fh.write("\n".join(lines) + "\n")
    print(f"files: {'everything' if files is None else len(files)}")
    print("jobs:", ", ".join(j for j in JOBS if j in jobs) or "none")
    print("browser:", ", ".join(g for g in GROUPS if g in groups) or "none")
    return 0


if __name__ == "__main__":
    sys.exit(main())
