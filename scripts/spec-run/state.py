#!/usr/bin/env python3
"""The state of a spec run: one JSON file the coordinator keeps, so a long run survives a lost
context and a new coordinator can pick it up. How a run goes: docs/agents/spec-run.md.

Every command reads the folder named by SPEC_RUN_DIR (a folder outside the repo, shared with
the implementers; the state is <folder>/state.json).

  state.py init --spec 12 --repo owner/name --branch spec-12 --worktree <path>
  state.py init --plan <path> --branch <branch> --worktree <path>
  state.py add T01 --issue 34 --title "..." [--blockers T02,T03] [--notes area.md] [--model m]
  state.py add T01 --ticket <path> --title "..." [--blockers T02,T03] [--notes area.md] [--model m]
  state.py model <name> '<json>'     what a ticket's model name means to the harness
  state.py set T01 status=running branch=spec-12-t01 hint="..."
  state.py set T01 hint=@<path>       read a value from a file; @@ escapes a leading @
  state.py get T01 [key]             one ticket, or one of its values
  state.py get integration [key]     the integration branch, its worktree, the spec, the repo
  state.py list                      every ticket: id, issue, status, branch
  state.py frontier                  tickets that can start: todo, with every blocker merged
  state.py note "<text>"             something the person must hear at the end of the run

A ticket's status is one of: todo, running, reported, merged, blocked, not-red.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import sys

STATUSES = ("todo", "running", "reported", "merged", "blocked", "not-red")


def path() -> pathlib.Path:
    folder = os.environ.get("SPEC_RUN_DIR")
    if not folder:
        sys.exit("state.py: set SPEC_RUN_DIR to the run's folder")
    return pathlib.Path(folder) / "state.json"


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
    add = sub.add_parser("add")
    add.add_argument("name")
    source = add.add_mutually_exclusive_group(required=True)
    source.add_argument("--issue", type=int)
    source.add_argument("--ticket", type=pathlib.Path)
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
    args = parser.parse_args()

    if args.cmd == "init":
        if args.plan is None and (args.spec is None or args.repo is None):
            init.error("provide --plan or both --spec and --repo")
        if (args.spec is None) != (args.repo is None):
            init.error("--spec and --repo must be provided together")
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
        return

    state = load()
    if args.cmd == "add":
        blockers = [b for b in args.blockers.split(",") if b]
        if args.issue is not None and "spec" not in state["integration"]:
            add.error("--issue requires a run initialized with --spec and --repo")
        if args.ticket is not None and "plan" not in state["integration"]:
            add.error("--ticket requires a run initialized with --plan")
        source = {"issue": args.issue} if args.ticket is None else {"ticket": str(args.ticket.resolve())}
        state["tickets"][args.name] = {
            **source,
            "title": args.title,
            "status": "todo",
            "blockers": blockers,
            "notes": args.notes,
            "model": args.model,
        }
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
            issue = f"#{t['issue']}" if "issue" in t else ""
            print(f"{name:5} {issue:6} {t['status']:9} {t.get('branch', ''):18} {t['title']}")
        return
    elif args.cmd == "frontier":
        print(" ".join(frontier(state)))
        return
    elif args.cmd == "note":
        state.setdefault("notes_for_user", []).append(args.text)
    save(state)


if __name__ == "__main__":
    main()
