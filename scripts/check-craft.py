#!/usr/bin/env python3
"""Rules 6 to 8 of scripts/check-craft.sh: three things a reviewer used to find by reading.

Test code is a *_tests.rs file, a file under tests/, or what follows `#[cfg(test)] mod` (or a
longer form such as `#[cfg(all(test, unix))] mod`) in any other file.

6. A test that awaits one connection on a fake server bounds the wait (docs/testing.md):
   `listener.accept().await` has `timeout(` on its line or the two before it. A server loop
   (`while let ... = listener.accept().await`) is not a wait and is left alone.
7. No test names the person's home folder: no `home_dir()` and no `load_ssh_config_hosts()`
   in test code, unless the line or the one before it says `craft: allow(real-home)` and why.
   Only a direct call is seen: a test that reaches the home folder through the code under
   test is still for a reviewer to find.
8. A type holding a secret keeps `Debug` out (CRAFT.md): no `#[derive(.. Debug ..)]` on a type
   with a field named passphrase, password, secret, pin or token that is a plain string. A
   `SecretString` hides itself and is fine.

Run from the repository root. Prints one line per break and exits 1 when there is one.
"""

import glob
import re
import sys

ACCEPT = re.compile(r"listener\.accept\(\)\s*\.await")
HOME = re.compile(r"\bhome_dir\(\)|\bload_ssh_config_hosts\(\)")
DERIVE = re.compile(r"\s*#\[derive\(([^)]*)\)\]")
SECRET = re.compile(r"\b(passphrase|password|secret|pin|token)\s*:\s*([^,/]+)")
# `#[cfg(test)]` and its longer forms, such as `#[cfg(all(test, unix))]`.
TEST_CFG = re.compile(r"\s*#\[cfg\(.*\btest\b")
TEST_MOD = re.compile(r"\s*(pub(\(\w+\))? )?mod \w+")


def tests_start(path, lines):
    """The index of the first line of test code; len(lines) when the file has none."""
    if path.endswith("_tests.rs") or "/tests/" in path:
        return 0
    for i, line in enumerate(lines[:-1]):
        if TEST_CFG.match(line) and "not(test)" not in line and TEST_MOD.match(lines[i + 1]):
            return i
    return len(lines)


def check(path):
    lines = open(path, encoding="utf-8").read().split("\n")
    tests_from = tests_start(path, lines)
    found = []

    for i in range(tests_from, len(lines)):
        line = lines[i]
        if line.lstrip().startswith("//"):
            continue
        if ACCEPT.search(line) and not re.match(r"\s*while\b", line):
            if "timeout(" not in " ".join(lines[max(0, i - 2) : i + 1]):
                found.append(f"a test waits on accept() with no timeout: {path}:{i + 1}")
        if HOME.search(line):
            if "craft: allow(real-home)" not in " ".join(lines[max(0, i - 1) : i + 1]):
                found.append(f"a test names the real home folder: {path}:{i + 1}")

    for i in range(tests_from):
        derive = DERIVE.match(lines[i])
        if not derive or not re.search(r"\bDebug\b", derive.group(1)):
            continue
        start = i + 1
        while start < tests_from and re.match(r"\s*(#\[|//)", lines[start]):
            start += 1
        if start >= tests_from or not re.search(r"\b(struct|enum)\b", lines[start]):
            continue
        depth = 0
        for k in range(start, tests_from):
            line = lines[k]
            field = SECRET.search(line)
            plain = field and "String" in field.group(2) and "Secret" not in field.group(2)
            if plain and not line.lstrip().startswith("//"):
                found.append(
                    f"Debug is derived on a type holding a secret: {path}:{k + 1} ({field.group(1)})"
                )
            depth += line.count("{") - line.count("}")
            if depth <= 0 and ("{" in "".join(lines[start : k + 1]) or ";" in line):
                break
    return found


def main():
    paths = sys.argv[1:] or sorted(glob.glob("crates/**/*.rs", recursive=True))
    found = [line for path in paths for line in check(path)]
    print("\n".join(found), end="\n" if found else "")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
