#!/usr/bin/env bash
# The test gate: the whole suite with its output kept and a time limit, so a test that hangs is
# stopped and named, and a test that fails is named without a second run.
#
#   scripts/test-gate.sh                 the workspace's tests
#   TERN_TEST_LIMIT=300 scripts/...      stop the run after 300 seconds (default 600)
#   TERN_TEST_TIMES=1 scripts/...        every test says how long it took (scripts/slow-tests.sh)
#
# The build is not timed, only the run. The full output is in target/test-gate.log. A run that
# passes says how many tests ran and how long they took.
set -euo pipefail
cd "$(dirname "$0")/.."
# Unix domain socket tests (agents::* and single_instance) bind sockets under TMPDIR, and
# macOS caps sockaddr_un.sun_path at 104 bytes (SUN_LEN). A sandboxed agent session's TMPDIR
# exceeds that; the per-user temp folder is short.
tmp=${TMPDIR:-}
if [ "$(uname -s)" = Darwin ] && [ "${#tmp}" -gt 64 ]; then
  TMPDIR=$(getconf DARWIN_USER_TEMP_DIR)
  export TMPDIR
fi
mkdir -p target
log=target/test-gate.log
limit=${TERN_TEST_LIMIT:-600}
late=target/test-gate.late
rm -f "$late"

cargo test -q --workspace --no-run 2>/dev/null

# Per-test times are an unstable libtest flag. A test binary takes it when RUSTC_BOOTSTRAP is
# set for it alone, through cargo's runner, so the build stays the ordinary one. Doc-tests do
# not take it and are left out of a timed run.
what="--workspace"
flags=""
if [ -n "${TERN_TEST_TIMES:-}" ]; then
  host=$(rustc -vV | sed -n 's/^host: //p')
  export "CARGO_TARGET_$(echo "$host" | tr 'a-z-' 'A-Z_')_RUNNER=env RUSTC_BOOTSTRAP=1"
  what="--workspace --lib --bins --tests"
  flags="-- -Z unstable-options --report-time"
fi

# Each job gets its own process group, so the limit stops cargo and every test binary under it.
set -m
began=$SECONDS
# shellcheck disable=SC2086  # two lists of words, split on purpose
cargo test $what $flags >"$log" 2>&1 &
run=$!
( sleep "$limit" && : > "$late" && kill -TERM -- -"$run" ) 2>/dev/null &
watch=$!
rc=0
wait "$run" 2>/dev/null || rc=$?
kill -TERM -- -"$watch" 2>/dev/null || true
wait "$watch" 2>/dev/null || true

if [ -e "$late" ]; then
  rm -f "$late"
  echo "tests: stopped after ${limit}s ($log). Still running then:"
  sed -n 's/^test \(.*\) has been running for over .*/  \1/p' "$log" | sort -u
  exit 1
fi
if [ "$rc" != 0 ]; then
  echo "tests: failed ($log):"
  grep -E '^test .* \.\.\. FAILED$|^error' "$log" | sed 's/^/  /' || true
  exit 1
fi
awk -v took=$((SECONDS - began)) '/^test result: / { passed += $4; ignored += $8 }
  END { printf "tests: %d passed, %d ignored, %d s\n", passed, ignored, took }' "$log"
