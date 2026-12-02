#!/usr/bin/env python3
"""Builds a seeded configuration per appearance, launches the dev-check app on it and takes named
pictures at set times. Called as `scripts/dev-check.sh screen ...`, never directly: that script
sets the working directory to the repository root and DEV_CHECK_CALLER_DIR to where it was typed.

    scripts/dev-check.sh screen <name> --out <dir> [--appearance light|dark|both]
        [--keys "<script>"] [--shots "<label>@<seconds>,..."]
        [--hosts <json>] [--tabs <json>] [--settings <json>] [--keymap <file>]
        [--config <dir>] [--window <W>x<H>]

For each appearance (light, then dark, unless --appearance picks one) the configuration is built
fresh at target/dev-check/screens/<name>-<appearance>/, so one screen's state never reaches the
next. --hosts, --tabs and --settings take a file's path or the JSON itself. --config uses a folder
made by hand as it is: one launch, no appearance laid over it, no suffix on the pictures; it
cannot be combined with the options that build a configuration. Relative paths are read from where
the command was typed.

Order: options are read, configurations built, then `dev-check.sh can-shot` is asked. When the
screen cannot be captured, each configuration folder is printed with the `keys` command a person
can run later, and the exit code is can-shot's (3 no permission, 4 locked); nothing is built with
cargo or launched. Otherwise each appearance is launched, the app is brought to the front, and
each picture is taken <seconds> after the launch (a picture whose time has already passed is taken
at once), to <out>/<label>-<appearance>.png. Exit 1 when a picture could not be taken. The app is
left running after the last picture."""
from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import time

ROOT = "target/dev-check"
APPEARANCES = {"light": ["light"], "dark": ["dark"], "both": ["light", "dark"]}
WORD = re.compile(r"[A-Za-z0-9._-]+")
DEFAULT_HOSTS = [
    {"name": "demo", "host": "127.0.0.1", "port": 2299, "user": "test"},
    {"name": "demo-cmd", "host": "127.0.0.1", "port": 2299, "user": "test",
     "passwordCommand": "printf hunter2"},
    {"name": "demo-2", "host": "127.0.0.1", "port": 2298, "user": "test"},
]
DEFAULT_TABS = {"tabs": [{"kind": "ssh", "alias": "demo"}, {"kind": "ssh", "alias": "demo-cmd"}],
                "active": 0}


class Usage(Exception):
    pass


def from_caller(path: str) -> str:
    return os.path.abspath(os.path.join(os.environ.get("DEV_CHECK_CALLER_DIR", "."), path))


def json_option(option: str, value: str, kind: type) -> object:
    path = from_caller(value)
    try:
        if os.path.isfile(path):
            with open(path) as f:
                value = f.read()
        parsed = json.loads(value)
    except (OSError, ValueError):
        raise Usage(f"{option}: {value[:60]!r} is neither a file nor JSON") from None
    if not isinstance(parsed, kind):
        want = "a list" if kind is list else "an object"
        raise Usage(f"{option}: the JSON must be {want}")
    return parsed


def parse_shots(text: str) -> list[tuple[str, float]]:
    shots = []
    for item in text.split(","):
        label, at, seconds = item.strip().rpartition("@")
        try:
            when = float(seconds)
        except ValueError:
            when = -1.0
        if not at or not WORD.fullmatch(label) or when < 0:
            raise Usage(f"--shots: {item!r} is not <label>@<seconds>")
        if label in [known for known, _ in shots]:
            raise Usage(f"--shots: the label {label!r} is given twice")
        shots.append((label, when))
    return shots


def read_options(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(prog="scripts/dev-check.sh screen", add_help=False)
    p.add_argument("name")
    p.add_argument("--out", required=True)
    p.add_argument("--appearance", choices=sorted(APPEARANCES))
    p.add_argument("--keys", default="sleep-300")
    p.add_argument("--shots")
    for option in ("hosts", "tabs", "settings", "keymap", "config", "window"):
        p.add_argument("--" + option)
    args = p.parse_args(argv)
    if not WORD.fullmatch(args.name):
        raise Usage(f"<name> {args.name!r}: letters, digits, '.', '_' and '-' only")
    if args.config:
        clash = [o for o in ("appearance", "hosts", "tabs", "settings", "keymap")
                 if getattr(args, o)]
        if clash:
            raise Usage("--config uses the folder as it is; it cannot be combined with "
                        + ", ".join("--" + o for o in clash))
        if not os.path.isdir(from_caller(args.config)):
            raise Usage(f"--config: {args.config!r} is not a folder")
    args.shots = parse_shots(args.shots or f"{args.name}@2")
    if args.window and not re.fullmatch(r"\d+x\d+", args.window):
        raise Usage("--window: expected <W>x<H>, e.g. 1100x700")
    args.hosts = json_option("--hosts", args.hosts, list) if args.hosts else DEFAULT_HOSTS
    args.tabs = json_option("--tabs", args.tabs, dict) if args.tabs else DEFAULT_TABS
    args.overlay = json_option("--settings", args.settings, dict) if args.settings else {}
    if args.keymap and not os.path.isfile(from_caller(args.keymap)):
        raise Usage(f"--keymap: {args.keymap!r} is not a file")
    return args


def build_config(args: argparse.Namespace, appearance: str) -> str:
    folder = os.path.abspath(f"{ROOT}/screens/{args.name}-{appearance}")
    shutil.rmtree(folder, ignore_errors=True)
    os.makedirs(folder)
    settings = {"appearance": appearance, "reopenTabs": True, "showStatusLine": True}
    settings.update(args.overlay)
    files = {"settings.json": settings,
             "hosts.json": {"version": 1, "connections": args.hosts},
             "tabs.json": args.tabs}
    for file, value in files.items():
        with open(os.path.join(folder, file), "w") as f:
            json.dump(value, f, indent=1)
            f.write("\n")
    if args.keymap:
        shutil.copyfile(from_caller(args.keymap), os.path.join(folder, "keymap.json"))
    return folder


def run(command: list[str], env: dict | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(command, capture_output=True, text=True, env=env)


def relay(result: subprocess.CompletedProcess) -> None:
    for text in (result.stdout, result.stderr):
        if text.strip():
            print(text.rstrip(), file=sys.stderr)


def activate() -> None:
    run(["osascript", "-e", 'tell application id "dev.tern.check" to activate'])


def take_shots(args: argparse.Namespace, folder: str, suffix: str, env: dict) -> int:
    launch = run(["scripts/dev-check.sh", "keys", args.keys, folder], env)
    started = time.time()
    if launch.returncode != 0:
        relay(launch)
        for label, _ in args.shots:
            print(f"dev-check screen: {label}{suffix}: not taken, the launch failed")
        return len(args.shots)
    activate()
    failed = 0
    out = from_caller(args.out)
    for label, seconds in args.shots:
        wait = seconds - (time.time() - started)
        if wait > 0:
            time.sleep(wait)
        target = os.path.join(out, f"{label}{suffix}.png")
        result = run(["scripts/dev-check.sh", "shot", target])
        if result.returncode == 1:  # no window in view: the Space may hold another app
            activate()
            time.sleep(1)
            result = run(["scripts/dev-check.sh", "shot", target])
        if result.returncode == 0:
            print(result.stdout.strip())
        else:
            failed += 1
            print(f"dev-check screen: {label}{suffix}: not taken")
            relay(result)
    return failed


def main(argv: list[str]) -> int:
    try:
        args = read_options(argv)
    except Usage as err:
        print(f"dev-check screen: {err}", file=sys.stderr)
        return 2
    except SystemExit as err:  # argparse already printed its message
        return int(err.code or 0)
    if args.config:
        runs = [(from_caller(args.config), "")]
    else:
        runs = [(build_config(args, a), "-" + a) for a in APPEARANCES[args.appearance or "both"]]
    probe = run(["scripts/dev-check.sh", "can-shot"])
    if probe.returncode != 0:
        sys.stderr.write(probe.stderr)
        prefix = f"TERN_DEV_WINDOW={args.window} " if args.window else ""
        for folder, _ in runs:
            print(f"config: {folder}")
            print(f"  {prefix}scripts/dev-check.sh keys {shlex.quote(args.keys)} {shlex.quote(folder)}")
        return probe.returncode
    env = dict(os.environ)
    if args.window:
        env["TERN_DEV_WINDOW"] = args.window
    failed = sum(take_shots(args, folder, suffix, env) for folder, suffix in runs)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
