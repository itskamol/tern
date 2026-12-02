#!/usr/bin/env bash
# Removes the worktrees of merged tickets of a spec run, and their build directories. A
# worktree is removed only when its branch is fully in the integration branch and it holds no
# uncommitted change. Branches are kept.
#
#   scripts/spec-run/reap.sh T01 T02 ...
#
# The run's folder is found as state.py finds it. A ticket's worktree is its `worktree` value
# in the state (state.py set T01 worktree=...); recording it is optional: when it is empty or
# not a folder, the worktree that has the ticket's branch checked out is taken. The same
# command works for tickets added with --issue, --ticket or --fix.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
state() { python3 "$here/state.py" "$@"; }
[ $# -gt 0 ] || { sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 3; }

SPEC_RUN_DIR=$(state where) || exit 3
export SPEC_RUN_DIR
tree=$(state get integration worktree) || exit 3
into=$(state get integration branch)
# The worktree that has branch $1 checked out, from the integration worktree's list.
checkout_of() {
  git -C "$tree" worktree list --porcelain \
    | awk -v ref="refs/heads/$1" '/^worktree /{wt=substr($0,10)} $0=="branch " ref {print wt; exit}'
}
for ticket in "$@"; do
  wt=$(state get "$ticket" worktree) || exit 3
  branch=$(state get "$ticket" branch)
  if [ -z "$wt" ] || [ ! -d "$wt" ]; then
    found=""
    if [ -n "$branch" ]; then found=$(checkout_of "$branch"); fi
    if [ -z "$found" ]; then
      echo "$ticket: no worktree at '$wt', and none has its branch '$branch' checked out"; continue
    fi
    echo "$ticket: no worktree recorded; $found has $branch checked out"
    wt=$found
  fi
  if [ "$(cd "$wt" && pwd -P)" = "$(cd "$tree" && pwd -P)" ]; then
    echo "$ticket: that is the integration worktree, kept"; continue
  fi
  if ! git -C "$tree" merge-base --is-ancestor "$branch" "$into"; then
    echo "$ticket: $branch is not fully in $into, kept"; continue
  fi
  dirty=$(git -C "$wt" status --porcelain)
  if [ -n "$dirty" ]; then echo "$ticket: uncommitted changes, kept:"; echo "$dirty" | head -5 | sed 's/^/  /'; continue; fi
  (cd "$wt" && "$tree/scripts/worktree-build.sh" drop) 2>&1 | sed 's/^/  /' || true
  if git -C "$tree" worktree remove "$wt"; then
    state set "$ticket" worktree=""
    echo "$ticket: removed $wt"
  fi
done
git -C "$tree" worktree prune
