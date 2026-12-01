#!/usr/bin/env python3
"""Hand-mutation: breaks one rule in a source file, runs the tests that should notice, and says
whether they did (docs/testing.md asks for this on risky logic; cargo-mutants covers only
tern-vault and tern-sync at push).

  scripts/mutate.py [--limit <seconds>] [-p <crate>] <file> '<old text>' '<new text>' <test filter>...
  scripts/mutate.py [--limit <seconds>] --from mutations.json

The old text must occur exactly once in the file. The tests run are those of the crate the
file is in; `-p <crate>` names another one, for a rule whose test lives in a crate that uses
it. A JSON file holds a list of {"file": ..., "old": ..., "new": ..., "tests": [...],
"why": ..., "package": ...} (the last two optional) and runs them in turn.

Each mutation's test run (not the build before it) gets --limit seconds, 120 by default. A
mutant can make a test spin for ever; at the limit the whole process group the run started is
killed (cargo and the test binary under it), the file is put back, and the batch goes on.

One line per mutation:
  caught     a test failed: the rule is tested (the failed tests are named)
  MISSED     every test passed with the rule broken: the test does not test it
  no build   the mutant does not compile, which says nothing about the tests
  no tests   no test matched the filters
  hung       the test run reached the limit and was killed: says nothing about the tests,
             but the mutant makes something spin or wait, so look at what it breaks
  skipped    the old text is absent or occurs more than once

The file is put back from a saved copy whatever happens (a failed build, Ctrl-C), so
uncommitted work in it stays. Only `kill -9` can leave a mutant behind: `git diff` shows it.
Exit 0 when every mutation was caught, 1 when one was MISSED, 2 otherwise (a hung run included:
it is not caught).
"""

from __future__ import annotations

import json
import os
import pathlib
import re
import shutil
import signal
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
DEFAULT_LIMIT = 120.0


def crate_of(path: pathlib.Path) -> str | None:
    parts = path.resolve().relative_to(ROOT).parts
    return parts[1] if len(parts) > 2 and parts[0] == "crates" else None


def run_group(
    cmd: list[str], limit: float | None
) -> tuple[subprocess.CompletedProcess, bool]:
    """Runs `cmd` as the head of its own process group and returns (result, timed_out). At the
    limit, or when this script is interrupted, the whole group goes: a spinning test binary
    outlives the cargo that started it, so killing cargo alone is not enough."""
    proc = subprocess.Popen(
        cmd,
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
    )

    def kill_group() -> None:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass

    try:
        out, err = proc.communicate(timeout=limit)
        timed_out = False
    except subprocess.TimeoutExpired:
        kill_group()
        out, err = proc.communicate()
        timed_out = True
    except BaseException:
        kill_group()
        proc.wait()
        raise
    # Whatever the run left behind in the group (a test that outlived cargo) goes too.
    kill_group()
    return subprocess.CompletedProcess(cmd, proc.returncode, out, err), timed_out


def cargo_test(crate: str, *args: str, limit: float | None = None):
    return run_group(["cargo", "test", "-q", "-p", crate, *args], limit)


def mutate(
    file: str,
    old: str,
    new: str,
    tests: list[str],
    package: str | None = None,
    limit: float = DEFAULT_LIMIT,
) -> tuple[str, str]:
    """Runs one mutation; returns the verdict and a detail for the same line."""
    src = pathlib.Path(file)
    if not src.is_absolute():
        src = ROOT / src
    if not src.is_file():
        return "skipped", f"no such file: {file}"
    crate = package or crate_of(src)
    if crate is None:
        return "skipped", f"{file} is not under crates/<name>/"
    if not tests:
        return "skipped", "no test filter given: name the tests that should fail"
    text = src.read_text()
    found = text.count(old)
    if found != 1 or old == new:
        return "skipped", f"the old text occurs {found} times in {file}, and must occur once"

    saved = tempfile.NamedTemporaryFile(prefix="mutate-", suffix=src.suffix, delete=False)
    saved.write(text.encode())
    saved.close()
    try:
        src.write_text(text.replace(old, new))
        build, _ = cargo_test(crate, "--no-run")
        if build.returncode != 0:
            error = next((ln for ln in build.stderr.splitlines() if ln.startswith("error")), "")
            return "no build", error
        run, timed_out = cargo_test(crate, "--", *tests, limit=limit)
        if timed_out:
            return "hung", f"no verdict after {limit:g}s; the run was killed"
        out = run.stdout + run.stderr
        failed = re.findall(r"^test (\S+) \.\.\. FAILED$", out, re.M) or re.findall(
            r"^---- (\S+) stdout ----$", out, re.M
        )
        passed = sum(int(n) for n in re.findall(r"test result: \w+\. (\d+) passed", out))
        if run.returncode != 0:
            return "caught", ", ".join(dict.fromkeys(t.split("::")[-1] for t in failed)) or "?"
        if passed == 0:
            return "no tests", "no test matched: " + " ".join(tests)
        return "MISSED", f"{passed} passed with the rule broken"
    finally:
        # A plain copy, so the file's time moves on and cargo builds the real code again.
        shutil.copyfile(saved.name, src)
        os.unlink(saved.name)


def main(argv: list[str]) -> int:
    limit = DEFAULT_LIMIT
    if argv and argv[0].startswith("--limit"):
        value = argv[0].partition("=")[2] if "=" in argv[0] else (argv[1] if len(argv) > 1 else "")
        argv = argv[1:] if "=" in argv[0] else argv[2:]
        try:
            limit = float(value)
        except ValueError:
            limit = 0
        if limit <= 0:
            print("--limit takes a number of seconds above 0", file=sys.stderr)
            return 2
    if len(argv) == 2 and argv[0] == "--from":
        todo = json.loads(pathlib.Path(argv[1]).read_text())
    elif len(argv) >= 6 and argv[0] in ("-p", "--package"):
        todo = [
            {"package": argv[1], "file": argv[2], "old": argv[3], "new": argv[4], "tests": argv[5:]}
        ]
    elif len(argv) >= 4 and not argv[0].startswith("-"):
        todo = [{"file": argv[0], "old": argv[1], "new": argv[2], "tests": argv[3:]}]
    else:
        print(__doc__.strip(), file=sys.stderr)
        return 2

    # Ctrl-C and a plain kill unwind through the `finally` that restores the file.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(130))
    worst = 0
    for m in todo:
        verdict, detail = mutate(
            m["file"], m["old"], m["new"], list(m.get("tests", [])), m.get("package"), limit
        )
        label = m.get("why") or m["old"].strip().splitlines()[0][:60]
        print(f"{verdict:8} {m['file']}: {label} ({detail})", flush=True)
        worst = max(worst, {"caught": 0, "MISSED": 1}.get(verdict, 2))
    return worst


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
