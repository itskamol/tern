#!/usr/bin/env bash
# Checks the spec-run scripts (state.py, brief.py, merge.sh, reap.sh) against a scratch repo and
# run folders under a temp folder: how the run's folder is found, fix tickets, frozen paths, the
# merge refusal, reap finding a worktree by its branch, and a state written by older scripts.
# One line per check; exit 1 when one fails. Git runs with a temp global config and no system
# config, so nothing outside the temp folder is written. No network: `gh` is never called.
#
#   scripts/spec-run/selftest.sh [<state.json>]
#
# With a state file (a copy of a live run's state), the old-state checks also run on a copy of
# it; they expect tickets F11 and T25 in it.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(cd "$(mktemp -d)" && pwd -P)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL="$tmp/global.gitconfig" GIT_CONFIG_NOSYSTEM=1
: >"$GIT_CONFIG_GLOBAL"
export GIT_AUTHOR_NAME=selftest GIT_AUTHOR_EMAIL=selftest@example.invalid
export GIT_COMMITTER_NAME=selftest GIT_COMMITTER_EMAIL=selftest@example.invalid
unset SPEC_RUN_DIR

fails=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }
check() { local name=$1; shift; if "$@"; then ok "$name"; else bad "$name"; fi; }
has() { grep -qF -- "$2" <<<"$1"; }
st() { python3 "$here/state.py" "$@"; }
brief() { python3 "$here/brief.py" "$@"; }
commit() { git -C "$1" add -A && git -C "$1" commit -qm "$2"; }

# The scratch repo: its main checkout is the integration worktree, on branch selftest-run.
repo="$tmp/repo" run="$tmp/run"
git init -q -b main "$repo"
mkdir -p "$repo/src" "$repo/docs"
echo a >"$repo/src/a.txt"
echo frozen >"$repo/docs/frozen.txt"
commit "$repo" base
git -C "$repo" checkout -q -b selftest-run

# 1. The resolver.
out=$(cd "$tmp" && st init --spec 1 --repo demo/repo --branch selftest-run --worktree "$repo" --dir "$run" 2>&1)
check "init prints what it recorded" has "$out" "recorded spec-run.selftest-run.dir=$run"
check "init writes the scratch repo's config" \
  [ "$(git -C "$repo" config --get spec-run.selftest-run.dir)" = "$run" ]
check "init writes no global config" [ ! -s "$GIT_CONFIG_GLOBAL" ]
check "init writes nothing in the repo this test lives in" \
  [ -z "$(git -C "$here" config --get spec-run.selftest-run.dir)" ]
check "the config is read by branch" [ "$(cd "$repo" && st where)" = "$run" ]
mkdir -p "$tmp/other"
check "the variable wins over the config" [ "$(cd "$repo" && SPEC_RUN_DIR="$tmp/other" st where)" = "$tmp/other" ]
out=$(cd "$tmp" && st where 2>&1)
code=$?
check "with neither, an error naming both ways" \
  eval '[ $code -ne 0 ] && has "$out" SPEC_RUN_DIR && has "$out" "spec-run.<branch>.dir"'
git -C "$repo" checkout -q -b elsewhere
out=$(cd "$repo" && st where 2>&1)
code=$?
check "another branch's checkout does not find the run" eval '[ $code -ne 0 ] && has "$out" "branch elsewhere"'
git -C "$repo" checkout -q selftest-run
mkdir -p "$tmp/plain"
echo "# plan" >"$tmp/plan.md"
before=$(git -C "$repo" config --get-regexp '^spec-run\.' | wc -l)
out=$(st init --plan "$tmp/plan.md" --branch plan-run --worktree "$tmp/plain" --dir "$tmp/run2" 2>&1)
check "init on a folder that is no checkout says so" has "$out" "is not a git checkout; recorded no spec-run.plan-run.dir"
check "... and records nothing" [ "$(git -C "$repo" config --get-regexp '^spec-run\.' | wc -l)" = "$before" ]
check "init with no folder is refused" eval '! st init --plan "$tmp/plan.md" --branch x --worktree "$tmp/plain" 2>/dev/null'

# 2. Fix tickets. From here on the spec run is found through the scratch repo's config.
cd "$repo" || exit 1
st add T01 --issue 2 --title "Clean change" --model m1
st add T02 --issue 3 --title "Touches a frozen file"
echo "Fix the thing." >"$tmp/fix-f01.md"
check "add --fix takes F01" [ "$(st add --fix --title "First fix" --brief "$tmp/fix-f01.md")" = F01 ]
check "add --fix takes F02" [ "$(st add --fix --title "Second fix")" = F02 ]
st add F13 --fix --title "Named fix"
check "add --fix takes F14 after F13" [ "$(st add --fix --title "Next fix")" = F14 ]
check "add --fix stores the brief as a path" [ "$(st get F01 brief)" = "$tmp/fix-f01.md" ]
check "add --issue still needs a name" eval '! st add --issue 9 --title x 2>/dev/null'
check "--brief goes with --fix only" eval '! st add T09 --issue 9 --title x --brief "$tmp/fix-f01.md" 2>/dev/null'
out=$(st list)
check "list shows a fix" eval 'grep -Eq "^F01 +fix +todo" <<<"$out"'

# Briefs, without a frozen list.
out=$(brief T01)
check "brief: issue ticket title" has "$out" "TITLE: Spec 1 · #2 Clean change"
check "brief: issue ticket request id" has "$out" "CLIENT_REQUEST_ID: spec1-t01-issue2"
check "brief: issue ticket points at the issue" has "$out" "- Ticket: gh issue view 2 --repo demo/repo"
check "brief: no frozen line without a frozen list" eval '! has "$out" "Do not change"'
out=$(brief F01 2)
check "brief: fix title" has "$out" "TITLE: Spec 1 · fix F01 First fix"
check "brief: fix request id" has "$out" "CLIENT_REQUEST_ID: spec1-f01-fix-2"
check "brief: fix opening" has "$out" "Carry out fix F01 of the run, in this worktree."
check "brief: fix names its brief" has "$out" "- What to fix: $tmp/fix-f01.md"
check "brief: fix names the spec" has "$out" "- Spec: $run/spec.md"
check "brief: fix branch" has "$out" "- Your branch: selftest-run-f01"
check "brief: fix progress file" has "$out" "$run/progress/F01.md"
check "brief: a fix with no brief has no What-to-fix line" eval '! has "$(brief F02)" "What to fix"'

# Frozen paths.
st freeze docs/frozen.txt docs/other.txt docs/frozen.txt
check "frozen lists each path once" [ "$(st frozen)" = "$(printf 'docs/frozen.txt\ndocs/other.txt')" ]
st unfreeze docs/other.txt
check "unfreeze drops a path" [ "$(st frozen)" = docs/frozen.txt ]
check "brief: frozen line" has "$(brief T01)" "- Do not change (the merge refuses a branch that does): docs/frozen.txt"
check "brief: frozen line on a fix" has "$(brief F01)" "- Do not change (the merge refuses a branch that does): docs/frozen.txt"

# A plan run's briefs, found through the variable.
echo "# ticket" >"$tmp/p01.md"
SPEC_RUN_DIR="$tmp/run2" st add P01 --ticket "$tmp/p01.md" --title "Plan ticket"
check "add --fix in a plan run takes F01" [ "$(SPEC_RUN_DIR="$tmp/run2" st add --fix --title "Plan fix")" = F01 ]
out=$(SPEC_RUN_DIR="$tmp/run2" brief P01)
check "brief: file ticket title" has "$out" "TITLE: P01 · Plan ticket"
check "brief: file ticket names its file" has "$out" "- Ticket: $tmp/p01.md"
out=$(SPEC_RUN_DIR="$tmp/run2" brief F01)
check "brief: plan fix title" has "$out" "TITLE: F01 · Plan fix"
check "brief: plan fix request id" has "$out" "CLIENT_REQUEST_ID: plan-run-f01"
check "brief: plan fix names the plan" has "$out" "- Plan: $tmp/plan.md"
check "brief: plan fix, no frozen list" eval '! has "$out" "Do not change"'
SPEC_RUN_DIR="$tmp/run2" st freeze src
check "brief: plan fix with a frozen folder" has "$(SPEC_RUN_DIR="$tmp/run2" brief F01)" "Do not change (the merge refuses a branch that does): src"

# 3. merge.sh: one worktree per ticket, none of them recorded in the state.
for t in t01 t02 f01; do git -C "$repo" worktree add -q -b "selftest-run-$t" "$tmp/wt-$t"; done
echo b >"$tmp/wt-t01/src/a.txt" && commit "$tmp/wt-t01" "t01"
echo changed >"$tmp/wt-t02/docs/frozen.txt" && commit "$tmp/wt-t02" "t02"
echo changed >"$tmp/wt-f01/docs/frozen.txt" && commit "$tmp/wt-f01" "f01 touches"
echo frozen >"$tmp/wt-f01/docs/frozen.txt" && echo c >"$tmp/wt-f01/src/c.txt" && commit "$tmp/wt-f01" "f01 back"
st set T01 branch=selftest-run-t01
st set T02 branch=selftest-run-t02
st set F01 branch=selftest-run-f01
out=$("$here/merge.sh" T01 T02 2>&1)
code=$?
check "merge: a clean branch merges" has "$out" "merged selftest-run-t01 (#2)"
check "merge: a frozen change exits 4" [ "$code" = 4 ]
check "merge: the refusal names the branch and file" \
  eval 'has "$out" "FROZEN selftest-run-t02 (#3) changes:" && has "$out" "  docs/frozen.txt"'
check "merge: the refused branch is not merged" \
  eval '! git -C "$repo" merge-base --is-ancestor selftest-run-t02 selftest-run && [ "$(st get T02 status)" = todo ]'
check "merge: the branch before it stays merged" [ "$(st get T01 status)" = merged ]
out=$("$here/merge.sh" F01 2>&1)
check "merge: a frozen file changed and changed back merges" has "$out" "merged selftest-run-f01 (F01)"
check "merge: the message names the fix's id" has "$(git -C "$repo" log -1 --format=%s)" "Merge ticket F01: First fix"
st unfreeze docs/frozen.txt
out=$("$here/merge.sh" T02 2>&1)
code=$?
check "merge: with no frozen list, the same branch merges" \
  eval '[ $code = 0 ] && has "$out" "merged selftest-run-t02 (#3)" && [ -z "$(st frozen)" ]'

# 4. reap.sh finds a worktree by its branch.
echo dirty >"$tmp/wt-t02/src/dirty.txt"
out=$("$here/reap.sh" T01 T02 2>&1)
check "reap: finds the worktree by its branch" has "$out" "T01: no worktree recorded; $tmp/wt-t01 has selftest-run-t01 checked out"
check "reap: removes it" eval 'has "$out" "T01: removed $tmp/wt-t01" && [ ! -d "$tmp/wt-t01" ]'
check "reap: keeps a worktree with an uncommitted change" \
  eval 'has "$out" "T02: uncommitted changes, kept:" && [ -d "$tmp/wt-t02" ]'
out=$("$here/reap.sh" T01 2>&1)
check "reap: says when no worktree has the branch" has "$out" "none has its branch 'selftest-run-t01' checked out"
cd "$tmp" || exit 1

# 5. A state written by today's scripts, before fix tickets and frozen paths.
old_state_checks() { # <run folder> <label> [<the frontier it must show>]
  local dir=$1 label=$2 want=${3-} before after
  export SPEC_RUN_DIR=$dir
  check "$label: list" eval 'st list | grep -q "^T25 "'
  if [ -n "$want" ]; then
    check "$label: frontier is $want" [ "$(st frontier)" = "$want" ]
  else
    check "$label: frontier" eval 'st frontier >/dev/null'
  fi
  check "$label: get F11" eval 'st get F11 | grep -q "\"issue\": 108"'
  check "$label: get T25 title" eval '[ -n "$(st get T25 title)" ]'
  check "$label: brief T25" eval 'brief T25 | grep -q "^TITLE: Spec 108 · #"'
  check "$label: brief F11 is an issue ticket" eval 'brief F11 | grep -q "CLIENT_REQUEST_ID: spec108-f11-issue108"'
  before=$(cat "$dir/state.json")
  st set T25 status="$(st get T25 status)"
  check "$label: an unchanged set rewrites the file byte for byte" [ "$(cat "$dir/state.json")" = "$before" ]
  st set T25 status=todo
  st set T25 status=running
  after=$(cat "$dir/state.json")
  check "$label: set T25 status changes one line" \
    [ "$(diff <(echo "$before") <(echo "$after") | grep -c '^[<>]')" -le 2 ]
  unset SPEC_RUN_DIR
}
mkdir -p "$tmp/old"
cat >"$tmp/old/state.json" <<'EOF'
{
 "integration": {
  "spec": 108,
  "repo": "demo/repo",
  "branch": "spec-108",
  "worktree": "/path/to/tern-spec-108"
 },
 "models": {
  "m1": {
   "providerInstanceId": "demo",
   "model": "demo-model"
  }
 },
 "tickets": {
  "F11": {
   "issue": 108,
   "title": "Review round fixes",
   "status": "merged",
   "blockers": [],
   "notes": "",
   "model": "m1",
   "branch": "spec-108-fix",
   "head": "7678d27",
   "merged": "5fdb2ce",
   "worktree": ""
  },
  "T01": {
   "issue": 109,
   "title": "Prefactor — tests move «out»",
   "status": "merged",
   "blockers": [],
   "notes": "",
   "model": "m1",
   "branch": "spec-108-t01",
   "worktree": "",
   "merged": "bb874a3",
   "head": "74780f9"
  },
  "T25": {
   "issue": 133,
   "title": "Documents: screenshots",
   "status": "todo",
   "blockers": [
    "T01",
    "F11"
   ],
   "notes": "",
   "model": "m1"
  }
 },
 "notes_for_user": []
}
EOF
old_state_checks "$tmp/old" "old state" T25
if [ $# -gt 0 ]; then
  mkdir -p "$tmp/live"
  cp "$1" "$tmp/live/state.json"
  old_state_checks "$tmp/live" "given state"
fi

if [ "$fails" -gt 0 ]; then echo "$fails failed"; exit 1; fi
echo "all passed"
