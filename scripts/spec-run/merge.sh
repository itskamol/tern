#!/usr/bin/env bash
# Merges ticket branches into the integration branch of a spec run, in the order given, in the
# integration worktree, and records each merge in the run's state.
#
#   SPEC_RUN_DIR=<folder> scripts/spec-run/merge.sh [--gates] T01 T02 ...
#
# Stops at the first conflict with exit 2: that merge is aborted, the ones before it stay.
# --gates runs scripts/gates.sh once after the merges; exit 1 when a gate fails (the merges
# stay, so the failure can be fixed or the merge reverted on the integration branch).
# Use the same command for a ticket added with state.py add T01 --ticket <path> --title "...".
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
state() { python3 "$here/state.py" "$@"; }

gates=0
if [ "${1:-}" = "--gates" ]; then gates=1; shift; fi
[ $# -gt 0 ] || { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 3; }

tree=$(state get integration worktree) || exit 3
cd "$tree" || exit 3
[ -z "$(git status --porcelain)" ] || { echo "merge: $tree has uncommitted changes"; git status --short; exit 3; }
[ "$(git branch --show-current)" = "$(state get integration branch)" ] \
  || { echo "merge: $tree is not on the integration branch"; exit 3; }

for ticket in "$@"; do
  branch=$(state get "$ticket" branch) || exit 3
  if [ -z "$branch" ] || ! git rev-parse -q --verify "refs/heads/$branch" >/dev/null; then
    echo "merge: $ticket has no branch to merge (state.py set $ticket branch=...; got '$branch')"
    exit 3
  fi
  issue=$(state get "$ticket" issue)
  title=$(state get "$ticket" title)
  label="$ticket"
  if [ -n "$issue" ]; then label="#$issue"; fi
  if git merge -q --no-ff --no-edit -m "Merge ticket $label: $title" "$branch" >/dev/null 2>&1; then
    state set "$ticket" status=merged merged="$(git rev-parse --short HEAD)" head="$(git rev-parse --short "$branch")"
    echo "merged $branch ($label) -> $(git rev-parse --short HEAD)"
  else
    echo "CONFLICT merging $branch ($label):"
    git diff --name-only --diff-filter=U | sed 's/^/  /'
    git merge --abort
    exit 2
  fi
done

if [ "$gates" = 1 ]; then scripts/gates.sh || exit 1; fi
