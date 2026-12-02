#!/usr/bin/env python3
"""Splits a branch's diff into named review areas, writing one diff and one file list per area.

  scripts/spec-run/review-targets.py --areas <file> --out <dir> [--base <ref>] [--repo <checkout>] [<area>...]
  scripts/spec-run/review-targets.py --self-test

The areas file has one rule per line: `<name> <regex>` (lines starting with `#` and blank lines
are ignored). Each changed path in `git diff <base>...HEAD` joins the first rule whose regex
matches (`re.search`); `<name> *` takes every path not matched by an earlier line. An unmatched
changed path is an error listing every such path.

For each selected area with changed files, writes `<out>/area-<name>.diff` and
`<out>/area-<name>.txt` (most changed lines first). Areas with no changed files write nothing.
When area names are given on the command line, only those areas are written.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import subprocess
import sys
import tempfile


def parse_areas(path: pathlib.Path) -> tuple[list[str], list[tuple[str, re.Pattern[str] | None]]]:
    """Returns (ordered unique area names, list of (name, compiled_regex_or_None_for_star))."""
    names: list[str] = []
    seen: set[str] = set()
    rules: list[tuple[str, re.Pattern[str] | None]] = []
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise ValueError(f"cannot read areas file '{path}': {exc}") from exc

    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            raise ValueError(f"{path}:{lineno}: expected '<name> <regex>' or '<name> *'")
        name, pattern = parts[0], parts[1].strip()
        if name not in seen:
            seen.add(name)
            names.append(name)
        if pattern == "*":
            rules.append((name, None))
        else:
            try:
                compiled = re.compile(pattern)
            except re.error as exc:
                raise ValueError(f"{path}:{lineno}: invalid regex '{pattern}': {exc}") from exc
            rules.append((name, compiled))

    if not rules:
        raise ValueError(f"{path}: no area rules defined")
    return names, rules


def run_git(repo: pathlib.Path, args: list[str]) -> str:
    res = subprocess.run(
        ["git", "-C", str(repo), *args],
        capture_output=True,
        text=True,
    )
    if res.returncode != 0:
        msg = res.stderr.strip() or f"git {' '.join(args)} failed (exit {res.returncode})"
        raise RuntimeError(msg)
    return res.stdout


def changed_files(repo: pathlib.Path, base: str) -> list[tuple[int, str]]:
    """Returns (changed_lines, path) for each file in `git diff <base>...HEAD`."""
    raw = run_git(repo, ["diff", "--no-renames", "--numstat", "-z", f"{base}...HEAD"])
    entries: list[tuple[int, str]] = []
    for record in raw.split("\0"):
        if not record:
            continue
        add, rem, path = record.split("\t", 2)
        count = 0 if add == "-" or rem == "-" else int(add) + int(rem)
        entries.append((count, path))
    return entries


def classify(
    entries: list[tuple[int, str]],
    area_names: list[str],
    rules: list[tuple[str, re.Pattern[str] | None]],
) -> tuple[dict[str, list[tuple[int, str]]], list[str]]:
    buckets: dict[str, list[tuple[int, str]]] = {name: [] for name in area_names}
    unmatched: list[str] = []
    for count, path in entries:
        assigned: str | None = None
        for name, pattern in rules:
            if pattern is None or pattern.search(path):
                assigned = name
                break
        if assigned is None:
            unmatched.append(path)
        else:
            buckets[assigned].append((count, path))
    for files in buckets.values():
        files.sort(key=lambda item: (-item[0], item[1]))
    return buckets, unmatched


def write_targets(
    repo: pathlib.Path,
    base: str,
    areas_file: pathlib.Path,
    out_dir: pathlib.Path,
    selected: list[str],
) -> int:
    try:
        area_names, rules = parse_areas(areas_file)
    except ValueError as exc:
        print(f"review-targets.py: {exc}", file=sys.stderr)
        return 2

    if selected:
        unknown = [name for name in selected if name not in area_names]
        if unknown:
            print(
                f"review-targets.py: unknown area(s): {', '.join(unknown)}"
                f" (defined: {', '.join(area_names)})",
                file=sys.stderr,
            )
            return 2
        targets = list(dict.fromkeys(selected))
    else:
        targets = area_names

    try:
        entries = changed_files(repo, base)
        head = run_git(repo, ["rev-parse", "--short", "HEAD"]).strip()
    except RuntimeError as exc:
        print(f"review-targets.py: {exc}", file=sys.stderr)
        return 1

    buckets, unmatched = classify(entries, area_names, rules)
    if unmatched:
        print(
            f"review-targets.py: {len(unmatched)} changed path(s) matched no area:",
            file=sys.stderr,
        )
        for path in sorted(unmatched):
            print(f"  {path}", file=sys.stderr)
        return 1

    out_dir.mkdir(parents=True, exist_ok=True)
    for name in targets:
        files = buckets[name]
        if not files:
            print(f"area-{name}: 0 files (nothing written) at {head}")
            continue
        paths = [path for _, path in files]
        changed_lines = sum(count for count, _ in files)
        try:
            diff = run_git(repo, ["diff", f"{base}...HEAD", "--", *paths])
        except RuntimeError as exc:
            print(f"review-targets.py: {exc}", file=sys.stderr)
            return 1
        (out_dir / f"area-{name}.txt").write_text(
            "".join(f"{path}\n" for path in paths), encoding="utf-8"
        )
        (out_dir / f"area-{name}.diff").write_text(diff, encoding="utf-8")
        diff_lines = len(diff.splitlines())
        print(
            f"area-{name}: {len(files)} files, {changed_lines} changed lines,"
            f" {diff_lines} diff lines at {head}"
        )
    return 0


def self_test() -> None:
    def check(label: str, cond: bool, detail: str = "") -> None:
        if not cond:
            sys.exit(
                f"review-targets.py --self-test failed: {label}"
                + (f" ({detail})" if detail else "")
            )

    with tempfile.TemporaryDirectory(prefix="review-targets-test-") as tmp:
        root = pathlib.Path(tmp)
        repo = root / "repo"
        repo.mkdir()

        def git(*args: str) -> str:
            return run_git(repo, list(args))

        git("init")
        git("config", "user.name", "Test")
        git("config", "user.email", "test@example.com")

        # Base commit with four files.
        for rel, body in [
            ("src/alpha.rs", "fn a() {}\n"),
            ("src/beta.rs", "fn b() {}\n"),
            ("docs/guide.md", "# guide\n"),
            ("notes/extra.txt", "one\n"),
        ]:
            p = repo / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(body, encoding="utf-8")
        git("add", ".")
        git("commit", "-m", "base")
        git("branch", "-M", "main")

        # Feature branch changing all four files (guide.md has more changed lines than extra.txt).
        git("checkout", "-b", "feature")
        (repo / "src/alpha.rs").write_text("fn a() { 1 }\n", encoding="utf-8")
        (repo / "src/beta.rs").write_text("fn b() { 2 }\n", encoding="utf-8")
        (repo / "docs/guide.md").write_text("# guide\nline 2\nline 3\nline 4\n", encoding="utf-8")
        (repo / "notes/extra.txt").write_text("one\ntwo\n", encoding="utf-8")
        git("add", ".")
        git("commit", "-m", "change four files")

        # Areas file: two regex lines (alpha matches both -> first-match rule), one empty area,
        # and a catch-all `*` line.
        areas_full = root / "areas.txt"
        areas_full.write_text(
            "# review areas\n"
            "first alpha\\.rs$\n"
            "second ^src/.*\\.rs$\n"
            "empty ^nonexistent/\n"
            "rest *\n",
            encoding="utf-8",
        )
        out = root / "out"
        rc = write_targets(repo, "main", areas_full, out, [])
        check("full run exits 0", rc == 0, f"rc={rc}")

        # Check written files and first-match rule.
        first_txt = (out / "area-first.txt").read_text(encoding="utf-8").splitlines()
        second_txt = (out / "area-second.txt").read_text(encoding="utf-8").splitlines()
        rest_txt = (out / "area-rest.txt").read_text(encoding="utf-8").splitlines()
        check("first-match rule puts alpha in first", first_txt == ["src/alpha.rs"], str(first_txt))
        check("second gets only beta", second_txt == ["src/beta.rs"], str(second_txt))
        check(
            "rest gets remaining sorted by changed lines",
            rest_txt == ["docs/guide.md", "notes/extra.txt"],
            str(rest_txt),
        )
        check("area-first.diff has alpha only", "src/alpha.rs" in (out / "area-first.diff").read_text(encoding="utf-8"))
        check("area-second.diff has beta only", "src/beta.rs" in (out / "area-second.diff").read_text(encoding="utf-8"))
        check("empty area writes nothing", not (out / "area-empty.txt").exists() and not (out / "area-empty.diff").exists())

        # Naming one area leaves the other files untouched.
        (out / "area-second.diff").write_text("KEEP-ME\n", encoding="utf-8")
        (out / "area-second.txt").write_text("KEEP-ME\n", encoding="utf-8")
        rc = write_targets(repo, "main", areas_full, out, ["first"])
        check("selective run exits 0", rc == 0, f"rc={rc}")
        check(
            "selective run leaves area-second untouched",
            (out / "area-second.diff").read_text(encoding="utf-8") == "KEEP-ME\n"
            and (out / "area-second.txt").read_text(encoding="utf-8") == "KEEP-ME\n",
        )

        # Unmatched paths cause an error listing them and write nothing.
        areas_strict = root / "areas-strict.txt"
        areas_strict.write_text(
            "first alpha\\.rs$\n"
            "second ^src/.*\\.rs$\n",
            encoding="utf-8",
        )
        out_strict = root / "out-strict"
        proc = subprocess.run(
            [
                sys.executable,
                str(pathlib.Path(__file__).resolve()),
                "--areas",
                str(areas_strict),
                "--out",
                str(out_strict),
                "--base",
                "main",
                "--repo",
                str(repo),
            ],
            capture_output=True,
            text=True,
        )
        check("unmatched exits 1", proc.returncode == 1, f"rc={proc.returncode}")
        check(
            "unmatched lists missing paths",
            "docs/guide.md" in proc.stderr and "notes/extra.txt" in proc.stderr,
            proc.stderr,
        )
        check("unmatched writes no output dir", not out_strict.exists())

    print("review-targets.py: self-test ok")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(
        prog="review-targets.py",
        description="Write per-area diff and file-list targets from git diff <base>...HEAD.",
    )
    parser.add_argument("--areas", type=pathlib.Path, help="Areas definition file")
    parser.add_argument("--out", type=pathlib.Path, help="Output directory")
    parser.add_argument("--base", default="fork/main", help="Base git ref (default: fork/main)")
    parser.add_argument(
        "--repo",
        type=pathlib.Path,
        default=pathlib.Path("."),
        help="Git checkout path (default: current directory)",
    )
    parser.add_argument("--self-test", action="store_true", help="Run built-in self-test")
    parser.add_argument("area", nargs="*", help="Optional area name(s) to write")
    args = parser.parse_args(argv)

    if args.self_test:
        self_test()
        return 0

    if not args.areas or not args.out:
        parser.error("--areas and --out are required (or pass --self-test)")

    return write_targets(args.repo, args.base, args.areas, args.out, args.area)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
