#!/usr/bin/env python3
"""Check that every vault page's YAML front matter parses (Moonkale + Sophia).

The site shows front matter that does not parse as text, and the page loses its
title and tags (an unquoted `: ` in a description is the usual cause). The
deploy only runs on pushes to master, so this runs in CI's fast job.
"""
import pathlib
import re
import sys

import yaml

repo = pathlib.Path(__file__).resolve().parent.parent
roots = [repo / "markdown", repo / "sophia"]
bad = []
for root in roots:
    if not root.exists():
        continue
    for page in sorted(root.rglob("*.md")):
        if "target" in page.parts or ".quartz" in page.parts:
            continue
        text = page.read_text(encoding="utf-8")
        match = re.match(r"---\n(.*?)\n---\n", text, re.S)
        if not match:
            continue
        try:
            yaml.safe_load(match.group(1))
        except yaml.YAMLError as error:
            first = str(error).splitlines()[0]
            bad.append(f"{page.relative_to(repo)}: {first} (quote the value)")
for line in bad:
    print(line)
print(f"front matter: {len(bad)} problem(s)")
sys.exit(1 if bad else 0)
