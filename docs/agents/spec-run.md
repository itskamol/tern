# A spec run

A spec with tickets is built on one **integration branch**: a coordinator hands each ticket to
an implementer in its own worktree, merges what comes back, and opens one pull request. The
`implement-spec` skill gives the shape; this is how it goes in tern, and which scripts do the
work. Each script's header says how to call it.

## The run's folder

One folder outside the repo, named by `SPEC_RUN_DIR` and read by the coordinator and every
implementer:

- `state.json`: every ticket's status, branch and worktree (`scripts/spec-run/state.py`). It
  is what a coordinator with a lost context starts again from.
- `spec.md`: the spec, saved once (`gh issue view <n> --repo <repo> > spec.md`), so no
  implementer fetches it again.
- area notes: one file per subsystem. They name functions and types, not line numbers: lines
  move as tickets merge.
- `progress/<ticket>.md`: what an implementer has finished so far.

## For the coordinator

Before the first step, `git worktree list`. Another run's integration worktree means the
repo is shared, and then one thing changes: remove only what this run made (worktrees,
branches, build directories), each by name. `reap.sh <ticket>` does that from the run's
state. A loop over a pattern such as `t3/*` takes another run's work with it.

1. **Base.** Fetch `fork` and start the integration branch from `fork/main`, in its own
   worktree. `fork` is where `main` is pushed; `origin` is upstream and is never pushed to. If
   local `main` is ahead of `fork/main`, stop and ask: either `main` is pushed first, or the
   pull request will carry those commits too.
2. **Baseline.** Run `scripts/gates.sh` on the base. A gate that is red before the first
   ticket is fixed on the integration branch first.
3. **State.** `state.py init`, one `state.py add` per ticket with its blockers, and the spec
   saved to `spec.md`. `state.py frontier` names the tickets that can start.
4. **Hand out.** `scripts/spec-run/brief.py <ticket>` prints the task for an implementer. Put
   what has landed since the ticket was written in the ticket's `hint`; a long one is read
   from a file with `state.py set <ticket> hint=@<path>` (any value can be; `@@text` stores
   `@text`). Start the whole frontier at once, and record each ticket as it goes out:
   `state.py set <ticket> status=running branch=<its branch> worktree=<its worktree>`.
   The frontier, `merge.sh` and `reap.sh` read those three.
5. **Merge.** On a report, `scripts/spec-run/merge.sh --gates <ticket>...`. It stops at a
   conflict; resolve that one by hand. Once the gates pass,
   `scripts/spec-run/reap.sh <ticket>...` removes the worktree and its build directory. The
   branch stays until the pull request merges.
6. **A run that died.** Read `progress/<ticket>.md` and `git log <integration>..<branch>`, and
   look at `git status` in its worktree for a file that was never added. Start the next
   implementer on that branch with the list of what is done.
7. **Review.** The `code-review` skill, against the base. The standards it reads are listed in
   `CODING_STANDARDS.md`.
8. **Before the pull request.** `scripts/smoke.sh`, `scripts/mcp-smoke.py --debug --tools-only`,
   and the checks by eye of every screen a ticket changed. `scripts/dev-check.sh can-shot`
   says whether this session can take them; when it cannot, the pull request stays a draft and
   lists each screen with its keys script.
9. **The pull request.** `git push fork <integration>` (the pre-push hook runs the gates), then
   a pull request on the fork against `main` that closes the spec and every ticket.

## A run from files, and one issue alone

- **Tickets as files.** `state.py init --plan <path> --branch <branch> --worktree <path>`,
  then `state.py add T01 --ticket <path> --title "..."`: a ticket has `--ticket` or
  `--issue`, not both, and a relative path is read from the folder the command runs in.
  `brief.py T01` points at the ticket and the plan, and `merge.sh T01` puts the ticket's id
  and title in the merge message. The implementer reports the ticket's id and leaves the
  `Refs` line out of its commit.
- **Work nobody may see before the person says how it lands** is such a run. Its folder
  holds the plan and the tickets, nothing is pushed, no issue or pull request is opened,
  and no `#<n>` goes into a branch name, a merge message or a commit: on the tracker it
  would link to an unrelated issue. `scripts/gates.sh --as-push` checks the branch as a push
  would, without pushing.
- **One issue, no run.** `brief.py --issue <n> --repo <owner/name> --base <branch> --seed
  <worktree> --branch <name> [--notes <folder>]` prints the task for one implementer and
  needs no run folder.

## For an implementer

You build one ticket. Nobody answers questions while you work: where the ticket and the spec
leave something open, decide it in the spirit of the spec and say so in your report.

### Set up, from the root of your worktree

1. Base on the integration branch (your worktree may start somewhere else):
   `git merge-base --is-ancestor <integration> HEAD || git reset --hard <integration>`
2. `git branch -m <your branch>`: it renames the branch your worktree started on, so none
   is left behind. On a detached `HEAD`, `git switch -c <your branch>`.
3. `scripts/worktree-build.sh seed <integration worktree>`, once, before the first cargo
   command.

### While you build

- Test-first. A ticket whose first criterion is a red test: write that test and run it
  against the code you started from. If it cannot be made red, change nothing else and report
  `not-red`.
- Stay inside your ticket. If the easy way through needs another ticket's work, do the
  smallest thing that keeps your ticket whole and name it in the report.
- `CRAFT.md` holds for every file you touch. A file stays under 800 lines by being split by
  responsibility. Clippy runs with `-D warnings`, so a new module needs its first real caller
  in the same ticket.
- `docs/testing.md`, "Conventions", has what a test here must and must not do.
- After each finished criterion, add a line to your progress file: the criterion, the commit,
  and the test you saw fail before the change.
- A screenshot: `scripts/dev-check.sh can-shot` first. If it says the screen cannot be
  captured, start nothing; report `screenshot not taken` with the keys script and how to seed
  any configuration it needs.

### Before you report

1. `scripts/gates.sh` passes. Run it in the foreground with a ten-minute limit on the command.
   If you changed `crates/tern-vault` or `crates/tern-sync`, run
   `scripts/gates.sh --as-push <integration>` in its place: the same gates, then the mutation
   run on the lines you changed, with nothing missed.
2. A test your change cannot have touched fails: run it alone twice
   (`cargo test -q -p <crate> -- <name>`). If it passes both times, run the gates again and
   name the test under NOTES. A test you did not break is not yours to change.
3. Break each rule the ticket calls mutation-checked and see its test fail:
   `scripts/mutate.py`.
4. Commit on your branch, subject in the style of `git log`, `Refs #<ticket>` in the body.
5. `git merge <integration>`. If it brought anything in, run the gates again.
6. Leave alone: pushing, pull requests, issue comments, other worktrees, the primary checkout.

### Your final message, in this shape

```
TICKET <issue number or ticket id>: done | not-red | blocked
BRANCH <name> HEAD <full sha>
GATES fmt=<pass|fail> clippy=<pass|fail> test=<pass|fail> craft=<pass|fail> mutants=<pass|fail|n/a>
RED
- <criterion>: <the test that failed before the change>
NOTES
- at most ten lines: what you decided that the ticket did not dictate, what you left out and
  why, a keys script for each screen to look at, anything to know before the merge.
```

## The shell on this Mac

- An agent's shell is zsh. Quote every pattern (`--include='*.rs'`,
  `git branch --list 'spec-12-*'`): an unquoted one that matches no file stops the command
  with `no matches found`.
- `${PIPESTATUS[0]}` is empty in zsh. To keep a command's exit code, send its output to a
  file and do not pipe it. A step that must run even when the one before it fails is its
  own command, not the tail of an `&&` chain.
- Anything longer than a line or two goes in a script file, not in a heredoc typed into the
  shell. A script's `/bin/bash` is 3.2 (no `mapfile`, no associative arrays) and `python3`
  is 3.9 (`from __future__ import annotations` for `str | None`).
- `sed -i` takes a suffix argument here: `sed -i '' -e 's/a/b/' file`.
- A command that takes minutes runs in the foreground with its time limit raised, and is not
  started in the background and then polled.
- Under an agent's sandbox `TMPDIR` is long, and macOS allows a Unix socket path 104 bytes.
  `scripts/test-gate.sh` shortens it for the test run; a test that binds a socket (`agents::*`,
  `single_instance`) started by hand needs `TMPDIR="$(getconf DARWIN_USER_TEMP_DIR)"`.
