#!/usr/bin/env bash
# Keeps this checkout's Cargo build directory under a size cap. Run by the Claude Code
# SessionEnd hook (.claude/settings.local.json); safe to run by hand at any time.
#
#   scripts/cargo-trim.sh            # cap from TERN_BUILD_LIMIT_GB, default 15
#   TERN_BUILD_LIMIT_GB=8 scripts/cargo-trim.sh
#
# Over the cap it first drops incremental/ (the part that grows with every edit), then, if still
# over, the whole build directory. target/ itself (the final binaries) is never touched. It never
# fails: a hook that errors would only get in the way.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 0
limit_kb=$(( ${TERN_BUILD_LIMIT_GB:-15} * 1024 * 1024 ))

dir=$(cargo metadata -q --format-version 1 --no-deps 2>/dev/null \
  | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("build_directory") or d["target_directory"])' 2>/dev/null)
[ -n "$dir" ] && [ -d "$dir" ] || exit 0
size() { du -sk "$1" 2>/dev/null | cut -f1; }

before=$(size "$dir")
(( before > limit_kb )) || exit 0
find "$dir" -maxdepth 3 -type d -name incremental -prune -exec rm -rf {} + 2>/dev/null
after=$(size "$dir")
if (( after > limit_kb )) && [ "$dir" != "$PWD/target" ]; then
  rm -rf "$dir"
  after=0
fi
echo "cargo-trim: $dir $((before / 1024)) MB -> $((after / 1024)) MB (cap $((limit_kb / 1024)) MB)"
