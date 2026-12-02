#!/usr/bin/env bash
# Prints the folder holding a dependency's source as cargo fetched it.
#
#   scripts/dep-src.sh <dependency>
#
# <dependency> is a workspace manifest's renamed name (e.g. gpui, gpui_platform) or a package's
# own name (e.g. gpui-pre, russh). Prints one folder per line when several versions are present.
# Exits 1 and lists package names containing <dependency> when nothing matches.

set -euo pipefail

if [ "$#" -ne 1 ] || [ -z "$1" ] || [ "$1" = "-h" ] || [ "$1" = "--help" ]; then
  echo "usage: scripts/dep-src.sh <dependency>" >&2
  [ "$#" -eq 1 ] && { [ "$1" = "-h" ] || [ "$1" = "--help" ]; } && exit 0
  exit 2
fi

root=$(cd "$(dirname "$0")/.." && pwd)

exec python3 - "$root/Cargo.toml" "$1" <<'PY'
from __future__ import annotations

import json
import os
import subprocess
import sys

manifest, query = sys.argv[1], sys.argv[2]

base_cmd = ["cargo", "metadata", "--format-version", "1", "--manifest-path", manifest]
res = subprocess.run([*base_cmd, "--offline"], capture_output=True, text=True)
if res.returncode != 0:
    res = subprocess.run(base_cmd, capture_output=True, text=True)
    if res.returncode != 0:
        sys.stderr.write(res.stderr)
        sys.exit(res.returncode)

meta = json.loads(res.stdout)
ws_members = set(meta.get("workspace_members", ()))
packages = meta.get("packages", ())

# A workspace manifest may rename a dependency (e.g. gpui -> gpui-pre).
target_names = {query}
renames: dict[str, set[str]] = {}
for pkg in packages:
    if pkg["id"] not in ws_members:
        continue
    for dep in pkg.get("dependencies", ()):
        rename = dep.get("rename")
        if rename:
            renames.setdefault(rename, set()).add(dep["name"])
            if rename == query:
                target_names.add(dep["name"])

dirs = sorted({
    os.path.dirname(pkg["manifest_path"])
    for pkg in packages
    if pkg["name"] in target_names
})

if dirs:
    for d in dirs:
        print(d)
    sys.exit(0)

needle = query.lower()
all_names = sorted({pkg["name"] for pkg in packages} | set(renames.keys()))
suggestions = [name for name in all_names if needle in name.lower()]
if suggestions:
    print(f"dep-src.sh: no package named '{query}'; names containing '{query}':", file=sys.stderr)
    for name in suggestions:
        if name in renames:
            targets = ", ".join(sorted(renames[name]))
            print(f"  {name} (-> {targets})", file=sys.stderr)
        else:
            print(f"  {name}", file=sys.stderr)
else:
    print(f"dep-src.sh: no package named '{query}'", file=sys.stderr)
sys.exit(1)
PY
