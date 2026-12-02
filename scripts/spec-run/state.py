#!/usr/bin/env python3
"""The state of a spec run: one JSON file the coordinator keeps, so a long run survives a lost
context and a new coordinator can pick it up. How a run goes: docs/agents/spec-run.md.

The run's folder is outside the repo and shared with the implementers; the state is
<folder>/state.json. Every command finds the folder the same way: SPEC_RUN_DIR when it is set,
otherwise `git config spec-run.<branch>.dir` for the branch checked out where the command runs
(`init` records that key, so the integration worktree needs no variable).

  state.py init --spec 12 --repo owner/name --branch spec-12 --worktree <path> [--dir <folder>]
  state.py init --plan <path> --branch <branch> --worktree <path> [--dir <folder>]
  state.py where                     the run's folder, as every command finds it
  state.py add T01 --issue 34 --title "..." [--blockers T02,T03] [--notes area.md] [--model m]
  state.py add T01 --ticket <path> --title "..." [--blockers T02,T03] [--notes area.md] [--model m]
  state.py add [F01] --fix --title "..." [--brief <path>] [--blockers ...] [--model m]
                                     a fix round's piece; without a name the next F<nn> is taken
  state.py model <name> '<json>'     what a ticket's model name means to the harness
  state.py set T01 status=running branch=spec-12-t01 hint="..."
  state.py set T01 hint=@<path>       read a value from a file; @@ escapes a leading @
  state.py get T01 [key]             one ticket, or one of its values
  state.py get integration [key]     the integration branch, its worktree, the spec, the repo
  state.py list                      every ticket: id, issue, status, branch
  state.py frontier                  tickets that can start: todo, with every blocker merged
  state.py note "<text>"             something the person must hear at the end of the run
  state.py freeze <path>...          git pathspecs no ticket may change (merge.sh refuses)
  state.py unfreeze <path>...
  state.py frozen                    the frozen pathspecs, one per line

A ticket's status is one of: todo, running, reported, merged, blocked, not-red.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys

STATUSES = ("todo", "running", "reported", "merged", "blocked", "not-red")


def git(*args: str, cwd: str | None = None) -> str | None:
    """A git command's output, or None when it fails."""
    done = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True)
    return done.stdout.strip() if done.returncode == 0 else None


def run_dir() -> pathlib.Path:
    """The run's folder: SPEC_RUN_DIR, else spec-run.<branch>.dir for the current branch."""
    folder = os.environ.get("SPEC_RUN_DIR")
    if folder:
        return pathlib.Path(folder)
    branch = git("branch", "--show-current")
    if branch:
        folder = git("config", "--get", f"spec-run.{branch}.dir")
        if folder:
            return pathlib.Path(folder)
    where = f"branch {branch}" if branch else "no branch checked out here"
    sys.exit(
        "state.py: no run folder: set SPEC_RUN_DIR, or run from the integration worktree, "
        f"whose branch has `git config spec-run.<branch>.dir` (state.py init records it; {where})"
    )


def path() -> pathlib.Path:
    return run_dir() / "state.json"


def record_dir(worktree: pathlib.Path, branch: str, folder: pathlib.Path) -> None:
    """Records spec-run.<branch>.dir in the repo that `worktree` is a checkout of."""
    top = git("rev-parse", "--show-toplevel", cwd=str(worktree)) if worktree.is_dir() else None
    if top is None or pathlib.Path(top).resolve() != worktree:
        print(
            f"state.py: {worktree} is not a git checkout; recorded no spec-run.{branch}.dir "
            f"(later: git -C <checkout> config spec-run.{branch}.dir {folder})"
        )
        return
    key = f"spec-run.{branch}.dir"
    if git("config", key, str(folder), cwd=str(worktree)) is None:
        sys.exit(f"state.py: could not write {key} in {worktree}")
    common = pathlib.Path(git("rev-parse", "--git-common-dir", cwd=str(worktree)) or ".git")
    config = (worktree / common).resolve() / "config"
    print(f"state.py: recorded {key}={folder} in {config}")


def next_fix(state: dict) -> str:
    numbers = [int(m.group(1)) for n in state["tickets"] if (m := re.fullmatch(r"F(\d+)", n))]
    return f"F{max(numbers, default=0) + 1:02d}"


def load() -> dict:
    try:
        return json.loads(path().read_text())
    except FileNotFoundError:
        sys.exit(f"state.py: no state at {path()} (run `state.py init` first)")


def save(state: dict) -> None:
    target = path()
    target.parent.mkdir(parents=True, exist_ok=True)
    scratch = target.with_suffix(".json.new")
    scratch.write_text(json.dumps(state, indent=1, ensure_ascii=False) + "\n")
    scratch.replace(target)


def ticket(state: dict, name: str) -> dict:
    try:
        return state["tickets"][name]
    except KeyError:
        sys.exit(f"state.py: no ticket {name}")


def frontier(state: dict) -> list[str]:
    tickets = state["tickets"]
    return [
        name
        for name, t in sorted(tickets.items())
        if t["status"] == "todo"
        and all(tickets[b]["status"] == "merged" for b in t.get("blockers", []))
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    init = sub.add_parser("init")
    init.add_argument("--spec", type=int)
    init.add_argument("--repo")
    init.add_argument("--plan", type=pathlib.Path)
    for flag in ("--branch", "--worktree"):
        init.add_argument(flag, required=True)
    init.add_argument("--dir", type=pathlib.Path)
    sub.add_parser("where")
    add = sub.add_parser("add")
    add.add_argument("name", nargs="?")
    source = add.add_mutually_exclusive_group(required=True)
    source.add_argument("--issue", type=int)
    source.add_argument("--ticket", type=pathlib.Path)
    source.add_argument("--fix", action="store_true")
    add.add_argument("--brief", type=pathlib.Path)
    add.add_argument("--title", required=True)
    add.add_argument("--blockers", default="")
    add.add_argument("--notes", default="")
    add.add_argument("--model", default="")
    model = sub.add_parser("model")
    model.add_argument("name")
    model.add_argument("target")
    put = sub.add_parser("set")
    put.add_argument("name")
    put.add_argument("pairs", nargs="+")
    get = sub.add_parser("get")
    get.add_argument("name")
    get.add_argument("key", nargs="?")
    sub.add_parser("list")
    sub.add_parser("frontier")
    note = sub.add_parser("note")
    note.add_argument("text")
    for cmd in ("freeze", "unfreeze"):
        sub.add_parser(cmd).add_argument("paths", nargs="+")
    sub.add_parser("frozen")
    args = parser.parse_args()

    if args.cmd == "init":
        if args.plan is None and (args.spec is None or args.repo is None):
            init.error("provide --plan or both --spec and --repo")
        if (args.spec is None) != (args.repo is None):
            init.error("--spec and --repo must be provided together")
        if args.dir is not None:
            os.environ["SPEC_RUN_DIR"] = str(args.dir)
        if not os.environ.get("SPEC_RUN_DIR"):
            init.error("name the run's folder with --dir or SPEC_RUN_DIR")
        folder = run_dir().resolve()
        if path().exists():
            sys.exit(f"state.py: {path()} exists already")
        integration = {}
        if args.spec is not None:
            integration.update(spec=args.spec, repo=args.repo)
        if args.plan is not None:
            integration["plan"] = str(args.plan.resolve())
        integration.update(branch=args.branch, worktree=str(pathlib.Path(args.worktree).resolve()))
        save(
            {
                "integration": integration,
                "models": {},
                "tickets": {},
                "notes_for_user": [],
            }
        )
        record_dir(pathlib.Path(args.worktree).resolve(), args.branch, folder)
        return
    if args.cmd == "where":
        print(run_dir().resolve())
        return

    state = load()
    if args.cmd == "add":
        blockers = [b for b in args.blockers.split(",") if b]
        if args.issue is not None and "spec" not in state["integration"]:
            add.error("--issue requires a run initialized with --spec and --repo")
        if args.ticket is not None and "plan" not in state["integration"]:
            add.error("--ticket requires a run initialized with --plan")
        if args.brief is not None and not args.fix:
            add.error("--brief goes with --fix")
        if args.name is None and not args.fix:
            add.error("a ticket added with --issue or --ticket needs a name")
        name = args.name or next_fix(state)
        if args.fix:
            source = {"fix": True}
            if args.brief is not None:
                source["brief"] = str(args.brief.resolve())
        elif args.ticket is None:
            source = {"issue": args.issue}
        else:
            source = {"ticket": str(args.ticket.resolve())}
        state["tickets"][name] = {
            **source,
            "title": args.title,
            "status": "todo",
            "blockers": blockers,
            "notes": args.notes,
            "model": args.model,
        }
        if args.name is None:
            print(name)
    elif args.cmd == "model":
        state["models"][args.name] = json.loads(args.target)
    elif args.cmd == "set":
        entry = ticket(state, args.name)
        for pair in args.pairs:
            key, _, value = pair.partition("=")
            if value.startswith("@@"):
                value = value[1:]
            elif value.startswith("@"):
                try:
                    with pathlib.Path(value[1:]).open(encoding="utf-8", newline="") as file:
                        value = file.read()
                except (OSError, ValueError) as error:
                    sys.exit(f"state.py: {key}: {error}")
            if key == "status" and value not in STATUSES:
                sys.exit(f"state.py: status is one of {', '.join(STATUSES)}")
            entry[key] = value
    elif args.cmd == "get":
        entry = state["integration"] if args.name == "integration" else ticket(state, args.name)
        if args.key:
            print(entry.get(args.key, ""))
        else:
            print(json.dumps(entry, indent=1, ensure_ascii=False))
        return
    elif args.cmd == "list":
        for name, t in sorted(state["tickets"].items()):
            issue = f"#{t['issue']}" if "issue" in t else "fix" if t.get("fix") else ""
            print(f"{name:5} {issue:6} {t['status']:9} {t.get('branch', ''):18} {t['title']}")
        return
    elif args.cmd == "frontier":
        print(" ".join(frontier(state)))
        return
    elif args.cmd == "note":
        state.setdefault("notes_for_user", []).append(args.text)
    elif args.cmd == "frozen":
        for frozen in state["integration"].get("frozen", []):
            print(frozen)
        return
    elif args.cmd == "freeze":
        frozen = state["integration"].setdefault("frozen", [])
        frozen += [p for p in dict.fromkeys(args.paths) if p not in frozen]
    elif args.cmd == "unfreeze":
        frozen = state["integration"].get("frozen", [])
        missing = [p for p in args.paths if p not in frozen]
        if missing:
            print(f"state.py: not frozen: {', '.join(missing)}", file=sys.stderr)
        state["integration"]["frozen"] = [p for p in frozen if p not in args.paths]
    save(state)


if __name__ == "__main__":
    main()
