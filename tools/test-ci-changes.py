#!/usr/bin/env python3
"""Tests of tools/ci-changes.py: its path lists against the crates' Cargo.toml files,
and what typical changes run. Offline, no cargo: python3 tools/test-ci-changes.py"""
import importlib.util
import re
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("ci_changes", ROOT / "tools/ci-changes.py")
ci = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci)

ALL = (set(ci.JOBS), set(ci.GROUPS))


def crate_graph():
    """{crate directory: directories of the workspace crates it depends on}, every
    feature and target included, dev-dependencies not."""
    root = tomllib.loads((ROOT / "Cargo.toml").read_text())
    shared = {n: d["path"] for n, d in root["workspace"]["dependencies"].items()
              if isinstance(d, dict) and "path" in d}
    graph = {}
    for member in root["workspace"]["members"]:
        for m in ROOT.glob(member):
            t = tomllib.loads((m / "Cargo.toml").read_text())
            deps = set()
            for table in [t, *t.get("target", {}).values()]:
                for kind in ("dependencies", "build-dependencies"):
                    for name, d in table.get(kind, {}).items():
                        if isinstance(d, dict) and "path" in d:
                            deps.add((m / d["path"]).resolve())
                        elif isinstance(d, dict) and d.get("workspace") and name in shared:
                            deps.add((ROOT / shared[name]).resolve())
            graph[m.resolve()] = deps
    rel = lambda p: p.relative_to(ROOT).as_posix() + "/"
    return {rel(k): {rel(d) for d in v} for k, v in graph.items()}


GRAPH = crate_graph()


def closure(*starts):
    seen, todo = set(), list(starts)
    while todo:
        c = todo.pop()
        if c not in seen:
            seen.add(c)
            todo += GRAPH.get(c, ())
    return seen


class PathLists(unittest.TestCase):
    def test_graph_is_read(self):
        self.assertGreater(len(GRAPH), 40)
        self.assertIn("packages/core/", closure("packages/web/"))

    def test_no_browser_crates_are_outside_the_web_build(self):
        self.assertFalse(closure("packages/web/") & set(ci.NO_BROWSER))

    def test_no_portable_crates_are_not_built_there(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        job = workflow[workflow.index("\n  portable:\n"):workflow.index("\n  test:\n")]
        names = {tomllib.loads((ROOT / c / "Cargo.toml").read_text())["package"]["name"]: c for c in GRAPH}
        built = [names[n] for n in re.findall(r"-p (\S+)", job)]
        self.assertGreater(len(built), 8)
        self.assertFalse(closure(*built) & set(ci.NO_PORTABLE))

    def test_sophia_lists(self):
        moonkale = [c for c in GRAPH if c.startswith("packages/")]
        sophia = [c for c in GRAPH if c.startswith("sophia/")]
        linked = {c for c in closure(*moonkale) if c.startswith("sophia/")}
        self.assertEqual(linked, set(ci.SOPHIA_LINKED))
        adapters = {c for c in moonkale if any(d.startswith("sophia/") for d in GRAPH[c])}
        self.assertEqual(adapters, set(ci.SOPHIA_ADAPTERS))
        uses = {c for c in closure(*sophia) if c.startswith("packages/")}
        self.assertEqual(uses, set(ci.SOPHIA_USES))

    def test_fuzzed_sources(self):
        used = re.findall(r'#\[path = "\.\./\.\./([^"]+)"\]', (ROOT / "fuzz/src/lib.rs").read_text())
        deps = tomllib.loads((ROOT / "fuzz/Cargo.toml").read_text())["dependencies"].values()
        used += [d["path"].removeprefix("../") + "/" for d in deps if isinstance(d, dict) and "path" in d]
        self.assertGreater(len(used), 5)
        for path in used:
            self.assertTrue(path.startswith(ci.FUZZED), path)

    def test_listed_paths_exist(self):
        for path in ci.NO_BROWSER + ci.NO_PORTABLE + ci.FUZZED + ci.SOPHIA_LINKED + ci.SOPHIA_ADAPTERS + ci.BUNDLES:
            self.assertTrue((ROOT / path).exists(), path)

    def test_every_suite_exists(self):
        for group in ci.E2E:
            for suite in f"{group['suites']} {group['codemirror_suites']}".split():
                self.assertTrue((ROOT / ci.E2E_DIR / f"{suite}.mjs").exists(), suite)

    def test_markdown_that_code_includes_is_not_documentation(self):
        for src in subprocess.check_output(["git", "ls-files", "*.rs"], cwd=ROOT, text=True).split("\n"):
            if not src:
                continue
            text = (ROOT / src).read_text(encoding="utf-8")
            for inc in re.findall(r'include_(?:str|bytes)!\(\s*"([^"]+\.md)"', text):
                path = ((ROOT / src).parent / inc).resolve().relative_to(ROOT).as_posix()
                self.assertFalse(ci.is_doc(path), f"{src} includes {path}")


class Classify(unittest.TestCase):
    def check(self, files, jobs, groups=()):
        self.assertEqual(ci.classify(files), (set(jobs.split()), set(groups)), files)

    def test_nothing(self):
        self.check([], "")
        self.check(["markdown/Home.md", "sophia/vault/x.md", "AGENTS.md", "packages/core/core.md"], "")
        self.check([".github/workflows/deploy.yml", "site/build.sh", ".github/labels.yml"], "")  # PR 46
        self.check(["assets/Moonkale.png", "packaging/Dockerfile", "flake.nix"], "")

    def test_everything(self):
        for f in ("Cargo.lock", ".github/workflows/ci.yml", ".github/actions/e/action.yml", "new-file.toml"):
            self.assertEqual(ci.classify(["markdown/Home.md", f]), ALL, f)
        self.assertEqual(ci.classify(None), ALL)

    def test_moonkale(self):
        self.check(["packages/shell/src/frame.rs"], "lint test portable", ci.GROUPS)
        self.check(["packages/core/src/lib.rs"], "lint test portable fuzz", ci.GROUPS)
        self.check(["packages/desktop/src/main.rs"], "lint test")
        self.check(["packages/services/remote/src/lib.rs"], "lint test portable")
        self.check(["packages/services/index/src/lib.rs"], "lint test portable sophia", ci.GROUPS)
        self.check(["packages/web/src/main.rs"], "lint test", ci.GROUPS)

    def test_julia(self):
        self.check(["julia/src/rx_codegen.rs"], "lint test julia", ci.GROUPS)
        self.check(["julia/Cargo.toml"], "lint test julia deps", ci.GROUPS)
        self.check(["julia/Moonkale.jl/src/Moonkale.jl"], "lint julia")
        self.check(["julia/README.md", "julia/lux.md"], "")

    def test_sophia(self):
        self.check(["sophia/crates/sophia-ingest/src/code.rs"], "lint sophia")
        self.check(["sophia/lang/std/nat.sph"], "lint sophia")
        self.check(["sophia/lang/sophialang.toml"], "lint sophia")
        self.check(["sophia/crates/sophia-store/src/kv.rs"], "lint sophia portable", ["sophia"])

    def test_suites(self):
        self.check([ci.E2E_DIR + "wiki.mjs"], "lint", ["smoke"])
        self.check([ci.E2E_DIR + "graph-rename.mjs"], "lint", ["structural"])
        self.check([ci.E2E_DIR + "flow.mjs"], "lint")  # not in CI
        self.check([ci.E2E_DIR + "chrome-controls.mjs"], "lint", ci.GROUPS)
        self.check([ci.E2E_DIR + "ci.json"], "lint", ci.GROUPS)
        self.check([ci.E2E_DIR + "corpus/06-math.md"], "lint", ci.GROUPS)

    def test_tools_and_bundles(self):
        self.check(["tools/ci-changes.py"], "lint")
        self.check(["tools/check-security.py"], "lint deps")
        self.check(["deny.toml"], "lint deps")
        self.check(["packages/js/katex/src/index.ts"], "lint js")
        self.check(["packages/code-view/assets/codemirror.js"], "lint test portable js fuzz deps", ci.GROUPS)
        self.check(["fuzz/corpus/math_delimiters/x.md"], "lint fuzz test")


class Green(unittest.TestCase):
    def test_jobs(self):
        ok = [("scope", "success"), ("tests", "success"), ("js", "skipped")]
        self.assertTrue(ci.jobs_green(ok))
        for c in ("cancelled", "failure"):
            self.assertTrue(ci.jobs_green([*ok, ("Portable macos-15 (advisory)", c)]))
            self.assertFalse(ci.jobs_green([*ok, ("browser", c)]))
        self.assertFalse(ci.jobs_green([]))
        self.assertFalse(ci.jobs_green([("Fuzz x (advisory)", "success")]))

    def test_advisory_jobs_are_named_so(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        jobs = re.split(r"\n(?=  [\w-]+:\n)", workflow[workflow.index("\njobs:"):])[1:]
        self.assertGreater(len(jobs), 8)
        for job in jobs:
            name = re.search(r"^    name: (.*)$", job, re.M)[1]
            self.assertEqual("(advisory)" in name, "\n    continue-on-error: true" in job, name)


class Base(unittest.TestCase):
    """find_base in a small repository: M1 - M2 on master, B1 - B2 - B3 on a branch from M2."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.addCleanup(setattr, ci, "ROOT", ci.ROOT)
        ci.ROOT = Path(self.dir.name)
        self.run_git("init", "-q", "-b", "master")
        self.c = {n: self.commit(n) for n in ("M1", "M2")}
        self.run_git("checkout", "-q", "-b", "topic")
        self.c |= {n: self.commit(n) for n in ("B1", "B2", "B3")}

    def run_git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false",
                        *args], cwd=ci.ROOT, check=True)

    def commit(self, name):
        (ci.ROOT / f"{name}é.rs").write_text(name)
        self.run_git("add", "-A")
        self.run_git("commit", "-q", "-m", name)
        return ci.git("rev-parse", "HEAD")

    def runs(self, *lines):
        return [[self.c[name], conclusion, name] for name, conclusion in map(str.split, lines)]

    def test_a_run_that_only_missed_an_advisory_job_counts(self):
        jobs = {"B3": ["success tests", "cancelled browser"], "B2": ["success tests", "cancelled macOS (advisory)"]}
        self.addCleanup(setattr, ci, "api", ci.api)
        ci.api = lambda path, jq, **query: jobs[path.split("/")[1]]
        self.assertEqual(ci.find_base("HEAD", self.runs("B3 failure", "B2 failure", "B1 success")), self.c["B2"])

    def test_failed_and_cancelled_runs_are_tested_again(self):
        base = ci.find_base("HEAD", self.runs("B2 cancelled", "B1 success"))
        self.assertEqual(ci.changed_files(base, "HEAD"), ["B2é.rs", "B3é.rs"])

    def test_a_branch_made_from_a_red_master_tests_its_commits_too(self):
        self.addCleanup(setattr, ci, "is_green", ci.is_green)
        ci.is_green = lambda conclusion, run: conclusion == "success"
        base = ci.find_base("HEAD", self.runs("M2 failure", "M1 success"))
        self.assertEqual(ci.changed_files(base, "HEAD"), ["B1é.rs", "B2é.rs", "B3é.rs", "M2é.rs"])

    def test_what_was_green_on_dev_is_not_run_again_on_master(self):
        self.run_git("checkout", "-q", "master")
        self.run_git("merge", "-q", "--no-ff", "-m", "merge", "topic")
        base = ci.find_base("HEAD", self.runs("B3 success", "M2 success"))
        self.assertEqual(ci.changed_files(base, "HEAD"), [])

    def test_green_runs_of_commits_outside_this_one_do_not_count(self):
        self.assertEqual(ci.find_base(self.c["M2"], [["0" * 40, "success", "1"], *self.runs("B1 success", "M1 success")]),
                         self.c["M1"])

    def test_nothing_to_compare_with(self):
        self.assertIsNone(ci.find_base("HEAD", []))
        self.assertIsNone(ci.changed_files(None, "HEAD"))


class Runs(unittest.TestCase):
    def test_only_master_starts_by_itself(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        triggers = workflow[workflow.index("\non:\n"):workflow.index("\npermissions:")]
        self.assertEqual(re.findall(r"^  ([\w-]+):", triggers, re.M), ["push", "workflow_dispatch"])
        self.assertIn("    branches: [master]\n", triggers)


if __name__ == "__main__":
    unittest.main()
