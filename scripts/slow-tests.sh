#!/usr/bin/env bash
# Says where the test gate's time goes: every test slower than a threshold, slowest first, and
# the time each test binary's tests took together. The gate slows down one test at a time;
# this is how to see which ones.
#
#   scripts/slow-tests.sh        tests that took over 2 seconds
#   scripts/slow-tests.sh 0.5    tests that took over half a second
#
# It is one run of the test gate with TERN_TEST_TIMES=1, so it takes as long as the gate and
# honours TERN_TEST_LIMIT. A test's time is its own wall time while other tests run beside it:
# a sum of them is work done, not the time the gate takes. The full output is in
# target/test-gate.log.
set -euo pipefail
cd "$(dirname "$0")/.."
over=${1:-2}

TERN_TEST_TIMES=1 scripts/test-gate.sh \
  || echo "slow-tests: the run did not pass; the times below are of the tests that finished"

python3 - target/test-gate.log "$over" <<'PY'
import re
import sys

log, over = sys.argv[1], float(sys.argv[2])
binary = "?"
tests = []
spent = {}
for line in open(log, errors="replace"):
    running = re.match(r"\s+Running .*?\(.*/([\w-]+?)-[0-9a-f]{16}\)", line)
    if running:
        binary = running.group(1)
        continue
    timed = re.match(r"test (\S+) \.\.\. \w+ <([\d.]+)s>", line)
    if timed:
        took = float(timed.group(2))
        tests.append((took, binary, timed.group(1)))
        total, count = spent.get(binary, (0.0, 0))
        spent[binary] = (total + took, count + 1)

slow = sorted((t for t in tests if t[0] > over), reverse=True)
print(f"{len(slow)} of {len(tests)} tests took over {over:g} s (slowest first):")
for took, name, test in slow:
    print(f"  {took:7.1f} s  {name}  {test}")
print("time spent in tests, by test binary (a sum of the tests' own times, not wall time):")
for name, (total, count) in sorted(spent.items(), key=lambda kv: -kv[1][0]):
    over_s = sum(t[0] for t in slow if t[1] == name)
    print(f"  {total:7.1f} s  {name} ({count} tests; {over_s:.0f} s of it in the slow ones)")
PY
