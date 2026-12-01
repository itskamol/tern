#!/usr/bin/env bash
# Removes the worktrees of merged tickets of a spec run, and their build directories. A
# worktree is removed only when its branch is fully in the integration branch and it holds no
# uncommitted change. Branches are kept.
#
#   SPEC_RUN_DIR=<folder> scripts/spec-run/reap.sh T01 T02 ...
#
# A ticket's worktree is the `worktree` value in the run's state (state.py set T01 worktree=...).
# The same command works for tickets added with either --issue or --ticket.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
state() { python3 "$here/state.py" "$@"; }
[ $# -gt 0 ] || { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; exit 3; }

tree=$(state get integration worktree) || exit 3
into=$(state get integration branch)
for ticket in "$@"; do
  wt=$(state get "$ticket" worktree) || exit 3
  branch=$(state get "$ticket" branch)
  if [ -z "$wt" ] || [ ! -d "$wt" ]; then echo "$ticket: no worktree at '$wt'"; continue; fi
  if [ "$wt" = "$tree" ]; then echo "$ticket: that is the integration worktree, kept"; continue; fi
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
