#!/usr/bin/env bash
# Merges ticket branches into the integration branch of a spec run, in the order given, in the
# integration worktree, and records each merge in the run's state.
#
#   scripts/spec-run/merge.sh [--gates] T01 T02 ...
#
# The run's folder is found as state.py finds it (SPEC_RUN_DIR, or the integration branch's
# spec-run.<branch>.dir). Exit codes: 2 at the first conflict (that merge is aborted, the ones
# before it stay); 4 when a branch changes a frozen path (state.py freeze): it is not merged,
# the files are listed, the ones before it stay; 3 for a call that cannot start; 1 when --gates
# (scripts/gates.sh once after the merges) fails, the merges staying so the failure can be fixed
# or reverted on the integration branch. Works the same for --issue, --ticket and --fix tickets.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
state() { python3 "$here/state.py" "$@"; }

gates=0
if [ "${1:-}" = "--gates" ]; then gates=1; shift; fi
[ $# -gt 0 ] || { sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 3; }

SPEC_RUN_DIR=$(state where) || exit 3
export SPEC_RUN_DIR
tree=$(state get integration worktree) || exit 3
into=$(state get integration branch) || exit 3
frozen=()
while IFS= read -r line; do frozen+=("$line"); done < <(state frozen)
cd "$tree" || exit 3
[ -z "$(git status --porcelain)" ] || { echo "merge: $tree has uncommitted changes"; git status --short; exit 3; }
[ "$(git branch --show-current)" = "$into" ] || { echo "merge: $tree is not on the integration branch"; exit 3; }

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
  if [ ${#frozen[@]} -gt 0 ]; then
    changed=$(git diff --name-only "$into...$branch" -- "${frozen[@]}")
    if [ -n "$changed" ]; then
      echo "FROZEN $branch ($label) changes:"
      echo "$changed" | sed 's/^/  /'
      exit 4
    fi
  fi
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
