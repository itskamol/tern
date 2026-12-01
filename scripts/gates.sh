#!/usr/bin/env bash
# The gates a push must pass, one line each: what the pre-push hook runs, and what to run before
# saying a change is done.
#
#   scripts/gates.sh                 fmt, clippy, the test gate, the craft rules
#   scripts/gates.sh --deny          the same, then cargo-deny (the pre-push hook adds it)
#   scripts/gates.sh --keep-going    run the gates after a failed one too
#
# About a minute on a warm build, and several after a dependency changed: run it in the
# foreground and give it ten. A failed gate says why (the files to format, clippy's first
# errors, the failed tests by name) and the gates after it are not run. Full output:
# target/gate-*.log and target/test-gate.log.
set -uo pipefail
cd "$(dirname "$0")/.."
export CARGO_INCREMENTAL=0

deny=0
keep=0
for arg in "$@"; do
  case "$arg" in
    --deny) deny=1 ;;
    --keep-going) keep=1 ;;
    *) echo "usage: scripts/gates.sh [--deny] [--keep-going]" >&2; exit 2 ;;
  esac
done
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

exit "$failed"
