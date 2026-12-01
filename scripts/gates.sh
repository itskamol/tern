#!/usr/bin/env bash
# The gates a push must pass, one line each: what the pre-push hook runs, and what to run before
# saying a change is done.
#
#   scripts/gates.sh                 fmt, clippy, the test gate, the craft rules
#   scripts/gates.sh --deny          the same, then cargo-deny (the pre-push hook adds it)
#   scripts/gates.sh --keep-going    run the gates after a failed one too
#   scripts/gates.sh --as-push [<base>]...
#       What the pre-push hook runs for a push of HEAD onto <base> (default: the merge-base of
#       HEAD and main), without pushing: the gates, cargo-deny when it is installed, and, when
#       cargo-mutants is installed, the mutation run on the lines changed in crates/tern-vault
#       and crates/tern-sync. The hook and scripts/check-merge.sh call it, so the sequence is
#       written here once. A <base> is a ref, or <base>..<head> for a head other than HEAD (a
#       push of several refs gives several); an empty base, ..<head>, means the merge-base of
#       <head> and main. The gates run once, on the working tree; only the mutated lines
#       follow the refs.
#
# About a minute on a warm build, and several after a dependency changed: run it in the
# foreground and give it ten. A failed gate says why (the files to format, clippy's first
# errors, the failed tests by name) and the gates after it are not run. Full output:
# target/gate-*.log and target/test-gate.log. The mutation run builds in a directory of its own
# under target/ that is removed when it ends: cargo-mutants builds in a copy of the tree, and
# .cargo/config.toml would key a ~280 MB build directory under ~/.cargo/build/ on that copy's
# path, one more for every run.
set -uo pipefail
cd "$(dirname "$0")/.."
export CARGO_INCREMENTAL=0

deny=0
keep=0
as_push=0
ranges=""
usage() { echo "usage: scripts/gates.sh [--deny] [--keep-going] [--as-push [<base>[..<head>]]...]" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --deny) deny=1 ;;
    --keep-going) keep=1 ;;
    --as-push) as_push=1 ;;
    -*) usage ;;
    *) [ "$as_push" = 1 ] || usage; ranges="$ranges $1" ;;
  esac
  shift
done
if [ "$as_push" = 1 ]; then
  command -v cargo-deny >/dev/null && deny=1
  [ -n "$ranges" ] || ranges="..HEAD"
fi
mkdir -p target
failed=0

# Whether the next gate runs: always until one fails, and after that only with --keep-going.
due() {
  if [ "$failed" = 0 ] || [ "$keep" = 1 ]; then return 0; fi
  echo "$1: not run"
  return 1
}
shown() { sed 's/^/  /' | head -"${1:-40}"; }

if due fmt; then
  if cargo fmt --all --check >target/gate-fmt.log 2>&1; then
    echo "fmt: pass"
  else
    echo "fmt: FAIL (cargo fmt --all fixes it)"
    grep -E '^Diff in ' target/gate-fmt.log | shown 20
    failed=1
  fi
fi

if due clippy; then
  if cargo clippy -q --workspace --all-targets -- -D warnings >target/gate-clippy.log 2>&1; then
    echo "clippy: pass"
  else
    echo "clippy: FAIL (target/gate-clippy.log)"
    grep -E -A6 '^(error|warning)' target/gate-clippy.log | shown 60
    failed=1
  fi
fi

if due test; then
  if scripts/test-gate.sh >target/gate-test.out 2>&1; then
    echo "test: pass ($(sed -n 's/^tests: //p' target/gate-test.out | tail -1))"
  else
    echo "test: FAIL"
    shown <target/gate-test.out
    failed=1
  fi
fi

if due craft; then
  if scripts/check-craft.sh >target/gate-craft.out 2>&1; then
    echo "craft: pass"
    shown <target/gate-craft.out
  else
    echo "craft: FAIL"
    shown <target/gate-craft.out
    failed=1
  fi
fi

if [ "$deny" = 1 ] && due deny; then
  if scripts/check-deny.sh >target/gate-deny.log 2>&1; then
    echo "deny: pass"
  else
    echo "deny: FAIL (target/gate-deny.log)"
    grep -E '^error|ID: |Solution: ' target/gate-deny.log | shown 30
    failed=1
  fi
fi

# The critical crates' changed lines must have tests that can fail (docs/testing.md). Only the
# lines the push changes in tern-vault and tern-sync are mutated, so it stays quick.
if [ "$as_push" = 1 ] && due mutants; then
  if ! command -v cargo-mutants >/dev/null; then
    echo "mutants: skipped (cargo-mutants is not installed)"
  else
    diff=target/gate-mutants.diff
    : >"$diff"
    for range in $ranges; do
      base=$range
      head=HEAD
      case "$range" in *..*) base=${range%%..*}; head=${range#*..} ;; esac
      [ -n "$head" ] || head=HEAD
      # From the merge-base, not from the base itself: a base that has moved on since must not
      # show its own new commits as changes of the push. An empty or unknown base means main.
      from=""
      [ -z "$base" ] || from=$(git merge-base "$base" "$head" 2>/dev/null) || from=""
      [ -n "$from" ] || from=$(git merge-base "$head" main 2>/dev/null) || from=""
      if [ -z "$from" ]; then
        echo "mutants: FAIL (no merge-base of '$head' with '${base:-main}' to take the changed lines from)"
        failed=1
        break
      fi
      git diff "$from" "$head" -- crates/tern-vault crates/tern-sync >>"$diff"
    done
    if [ "$failed" = 1 ]; then
      : # the line above says why
    elif [ ! -s "$diff" ]; then
      echo "mutants: pass (no changed lines in tern-vault, tern-sync)"
    else
      build=$(mktemp -d "$PWD/target/mutants-build.XXXXXX")
      trap 'rm -rf "$build"' EXIT
      trap 'exit 130' INT TERM
      # The copy builds into its own target/ too: a shared CARGO_TARGET_DIR is not for a mutant.
      env -u CARGO_TARGET_DIR CARGO_BUILD_BUILD_DIR="$build" cargo mutants -p tern-vault -p tern-sync --in-diff "$diff" \
        --output target/gate-mutants >target/gate-mutants.log 2>&1
      rc=$?
      rm -rf "$build"
      case $rc in
        0)
          # Changed lines that hold nothing to mutate (a comment, an example) give no summary.
          tested=$(grep -E 'mutants tested' target/gate-mutants.log | tail -1)
          echo "mutants: pass (${tested:-nothing to mutate in the changed lines})"
          ;;
        2)
          echo "mutants: FAIL (a changed line has no test that fails when it breaks; target/gate-mutants.log)"
          grep -E 'MISSED|TIMEOUT' target/gate-mutants.log | shown 20
          failed=1
          ;;
        *)
          echo "mutants: FAIL (cargo mutants exited $rc; target/gate-mutants.log)"
          tail -n 10 target/gate-mutants.log | shown 10
          failed=1
          ;;
      esac
    fi
  fi
fi

exit "$failed"
