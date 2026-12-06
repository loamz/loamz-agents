#!/usr/bin/env python3
"""Fails when a direct dependency of the Rust workspace has no entry in rs/DEPENDENCIES.toml saying who backs it (see that file for the rule)."""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

rs = Path(__file__).resolve().parent.parent / "rs"
meta = json.loads(
    subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        cwd=rs,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
)
ours = {p["name"] for p in meta["packages"]}
direct = {d["name"] for p in meta["packages"] for d in p["dependencies"] if d["name"] not in ours}
listed = tomllib.loads((rs / "DEPENDENCIES.toml").read_text())
missing = sorted(direct - set(listed))
unbacked = sorted(
    n
    for n, v in listed.items()
    if not str(v.get("backed_by", "")).strip() or not str(v.get("why", "")).strip()
)
stale = sorted(set(listed) - direct)
for n in missing:
    print(f"no entry: {n}  (add it to rs/DEPENDENCIES.toml: who backs it, and why we need it)")
for n in unbacked:
    print(f"incomplete entry: {n}")
for n in stale:
    print(f"not used any more: {n}  (remove its entry)")
print(f"{len(direct)} direct dependencies, {len(listed)} entries")
sys.exit(1 if missing or unbacked or stale else 0)
