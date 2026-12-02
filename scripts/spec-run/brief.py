#!/usr/bin/env python3
"""Prints what to hand an implementer for one ticket of a spec run: a title, the model target,
a request id, and the task text. The task is a set of pointers, not a copy: the working
agreement lives in docs/agents/spec-run.md. Tickets can be tracker issues, local files, or a fix
round's pieces (state.py add --fix). The run's folder is found as state.py finds it.

  scripts/spec-run/brief.py T01 [<attempt>]
  scripts/spec-run/brief.py --issue <n> --repo <owner/name> --base <branch>
      --seed <worktree> --branch <name> [--notes <folder>]

A ticket's `hint` (state.py set T01 hint="...") is added to the task: what has landed since the
ticket was written, or what another ticket running beside it owns. The run's frozen paths
(state.py freeze) are listed in the task as paths not to change.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent

INSTRUCTIONS = [
    "",
    "1. Call the Skill tool with `tdd` before anything else (no Skill tool: read the `tdd`",
    "   skill's SKILL.md). The ticket is built test-first.",
    '2. Read `docs/agents/spec-run.md`, "For an implementer": the set-up, the gates, what',
    "   stays untouched, and the shape of your final message. Follow it exactly.",
    "3. Build the ticket.",
    "",
]


def state(*args: str) -> str:
    done = subprocess.run(
        [sys.executable, str(HERE / "state.py"), *args], capture_output=True, text=True
    )
    if done.returncode != 0:
        sys.exit(done.stderr.strip() or f"brief.py: state.py {' '.join(args)} failed")
    return done.stdout.strip()


def issue_brief() -> None:
    parser = argparse.ArgumentParser(description="Print a brief for a standalone issue.")
    parser.add_argument("--issue", type=int, required=True)
    for flag in ("--repo", "--base", "--seed", "--branch"):
        parser.add_argument(flag, required=True)
    parser.add_argument("--notes")
    args = parser.parse_args()
    print("TITLE:", f"{args.repo} · #{args.issue}"[:90])
    print("CLIENT_REQUEST_ID:", f"{args.repo.replace('/', '-')}-issue{args.issue}")
    print("TASK:")
    lines = [
        f"Implement issue #{args.issue} on {args.repo}, in this worktree.",
        *INSTRUCTIONS,
        f"- Ticket: gh issue view {args.issue} --repo {args.repo}",
        f"- Integration branch (local; base your work on it): {args.base}",
        f"- Integration worktree (seed your build from it): {args.seed}",
        f"- Your branch: {args.branch}",
    ]
    if args.notes:
        lines.append(f"- Notes folder: {args.notes}")
    print("\n".join(lines))


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit(__doc__.strip())
    if sys.argv[1].startswith("--"):
        issue_brief()
        return
    name = sys.argv[1]
    attempt = f"-{sys.argv[2]}" if len(sys.argv) > 2 else ""
    folder = pathlib.Path(state("where"))
    whole = json.loads((folder / "state.json").read_text())
    ticket = json.loads(state("get", name))
    run = whole["integration"]
    branch = run["branch"]
    models = whole.get("models", {})

    source = ""
    if ticket.get("fix"):
        if "plan" in run:
            title = f"{name} · {ticket['title']}"
            request_id = f"{branch}-{name.lower()}{attempt}"
        else:
            title = f"Spec {run['spec']} · fix {name} {ticket['title']}"
            request_id = f"spec{run['spec']}-{name.lower()}-fix{attempt}"
        opening = f"Carry out fix {name} of the run, in this worktree."
        if ticket.get("brief"):
            source = f"- What to fix: {ticket['brief']}"
    elif "ticket" in ticket:
        title = f"{name} · {ticket['title']}"
        request_id = f"{branch}-{name.lower()}{attempt}"
        opening = f"Implement ticket {name} of the plan, in this worktree."
        source = f"- Ticket: {ticket['ticket']}"
    else:
        spec, repo, issue = run["spec"], run["repo"], ticket["issue"]
        title = f"Spec {spec} · #{issue} {ticket['title']}"
        request_id = f"spec{spec}-{name.lower()}-issue{issue}{attempt}"
        opening = f"Implement ticket #{issue} of spec issue {spec} on {repo}, in this worktree."
        source = f"- Ticket: gh issue view {issue} --repo {repo}"
    if "plan" in run and "issue" not in ticket:
        plan = f"- Plan: {run['plan']} (read the parts that name your ticket's area)"
    else:
        plan = f"- Spec: {folder / 'spec.md'} (read the parts that name your ticket's area)"

    print("TITLE:", title[:90])
    if ticket.get("model") in models:
        print("TARGET:", json.dumps(models[ticket["model"]]))
    print("CLIENT_REQUEST_ID:", request_id)
    print("TASK:")
    lines = [
        opening,
        *INSTRUCTIONS,
        *([source] if source else []),
        plan,
        f"- Integration branch (local; base your work on it): {branch}",
        f"- Integration worktree (seed your build from it): {run['worktree']}",
        f"- Your branch: {branch}-{name.lower()}",
        f"- Progress file (one line per finished criterion): {folder / 'progress' / (name + '.md')}",
    ]
    if ticket.get("notes"):
        lines.append(f"- Area notes: {folder / ticket['notes']}")
    if run.get("frozen"):
        frozen = ", ".join(run["frozen"])
        lines.append(f"- Do not change (the merge refuses a branch that does): {frozen}")
    if ticket.get("hint"):
        lines += ["", ticket["hint"]]
    print("\n".join(lines))


if __name__ == "__main__":
    main()
