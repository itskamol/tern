#!/usr/bin/env python3
"""Writes the reports of the agents a coordinator started out of its own session log, one file
per agent, whole. A coordinator that types a report into a file again shortens it and pays for
every word twice.

  scripts/spec-run/save-agent-reports.py <out dir> [--match <regex>] [--transcript <path>] [--list]

A report is found in three places of a Claude Code session log:
- the result of an `Agent` call that ran in the foreground;
- the notification a background `Agent` call sends when it finishes;
- the message a delegated task of T3 Code sends when it finishes.

The file is named after the agent's description or the task's title: "EGM r3 design area A" is
written to egm-r3-design-area-a.md. `--match` keeps the agents whose description or title the
regex finds (case ignored). An agent that reported more than once is written as it last
reported. `--list` names what would be written and writes nothing.

Without `--transcript` the log is the one of the session that runs the command
(~/.claude/projects/*/<CLAUDE_CODE_SESSION_ID>.jsonl). Agents of a harness that keeps no such
log are not seen.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import pathlib
import re
import sys

HAND_BACK = "[Subagent hand-back]"
FOLLOWS = "The report follows:"
NOTICE = re.compile(
    r"<task-notification>.*?<tool-use-id>(?P<id>[^<]+)</tool-use-id>.*?<status>(?P<status>[^<]*)</status>"
    r".*?<result>(?P<body>.*)</result>",
    re.S,
)
DELEGATED = re.compile(
    r"\ADelegated task (?P<id>\S+) \((?P<title>.*?)\) in child thread \S+ \[(?P<status>[\w -]+)\]:\n(?P<body>.*)\Z",
    re.S,
)


def transcript() -> pathlib.Path:
    session = os.environ.get("CLAUDE_CODE_SESSION_ID")
    if not session:
        sys.exit("save-agent-reports: give --transcript <path> (no CLAUDE_CODE_SESSION_ID here)")
    found = glob.glob(os.path.expanduser(f"~/.claude/projects/*/{session}.jsonl"))
    if not found:
        sys.exit(f"save-agent-reports: no log of session {session} under ~/.claude/projects")
    return pathlib.Path(found[0])


def text_of(content) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(part.get("text", "") for part in content if isinstance(part, dict))
    return ""


def foreground(text: str) -> str | None:
    """The report inside an `Agent` call's result: past the preface, before the id line, and
    without the two spaces the harness puts in front of every line."""
    if HAND_BACK not in text or FOLLOWS not in text:
        return None
    body = text[text.index(FOLLOWS) + len(FOLLOWS) :]
    end = body.rfind("\nagentId:")
    if end >= 0:
        body = body[:end]
    return "\n".join(line[2:] if line.startswith("  ") else line for line in body.split("\n"))


def slug(name: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")[:80] or "agent"


def reports(path: pathlib.Path) -> list[dict]:
    """Every agent's last report, in the order the agents first reported."""
    described: dict[str, str] = {}
    found: dict[str, dict] = {}

    def keep(key: str, name: str, kind: str, status: str, body: str) -> None:
        found[key] = {**found.get(key, {}), "name": name, "kind": kind, "status": status, "body": body}

    with path.open(errors="replace") as lines:
        for line in lines:
            try:
                row = json.loads(line)
            except ValueError:
                continue
            content = (row.get("message") or {}).get("content")
            if row.get("type") == "assistant" and isinstance(content, list):
                for block in content:
                    if isinstance(block, dict) and block.get("type") == "tool_use" and block.get("name") == "Agent":
                        described[block["id"]] = (block.get("input") or {}).get("description") or block["id"]
                continue
            if row.get("type") == "user" and isinstance(content, list):
                for block in content:
                    if not isinstance(block, dict) or block.get("type") != "tool_result":
                        continue
                    call = block.get("tool_use_id")
                    body = foreground(text_of(block.get("content"))) if call in described else None
                    if body is not None:
                        keep(call, described[call], "agent", "completed", body)
            text = message_to_the_session(row, content)
            for block in re.findall(r"<task-notification>.*?</task-notification>", text, re.S):
                notice = NOTICE.search(block)
                if notice and notice["id"] in described:
                    keep(notice["id"], described[notice["id"]], "background agent", notice["status"], notice["body"])
            delegated = DELEGATED.match(text)
            if delegated:
                keep(delegated["id"], delegated["title"], "delegated task", delegated["status"], delegated["body"])
    return list(found.values())


def message_to_the_session(row: dict, content) -> str:
    """What a row says to the session from outside a tool call. A message that comes between
    turns is a `user` row; one that comes while the session works is queued, and the log then
    has it as a `queue-operation` row and as an attachment, never as a `user` row."""
    if row.get("type") == "user":
        return text_of(content)
    if row.get("type") == "queue-operation" and row.get("operation") == "enqueue":
        return text_of(row.get("content"))
    attachment = row.get("attachment")
    if isinstance(attachment, dict) and attachment.get("type") == "queued_command":
        return text_of(attachment.get("prompt"))
    return ""


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("out", type=pathlib.Path)
    parser.add_argument("--match", default="")
    parser.add_argument("--transcript", type=pathlib.Path)
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()

    wanted = re.compile(args.match, re.I)
    kept = [r for r in reports(args.transcript or transcript()) if wanted.search(r["name"])]
    if not kept:
        print("save-agent-reports: no report matches", file=sys.stderr)
        return 1
    if not args.list:
        args.out.mkdir(parents=True, exist_ok=True)
    taken: dict[str, int] = {}
    for report in kept:
        name = slug(report["name"])
        taken[name] = taken.get(name, 0) + 1
        if taken[name] > 1:
            name = f"{name}-{taken[name]}"
        body = report["body"].strip("\n") + "\n"
        if not args.list:
            (args.out / f"{name}.md").write_text(body)
        print(f"{name}.md  {len(body.splitlines())} lines  {report['kind']}, {report['status']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
