# A review loop on a branch's code

A branch too large to read in one go is read by **fresh** reviewers, by area, in rounds: a
reviewer starts from its task alone and keeps nothing between rounds; the coordinator keeps
the memory, checks what comes back against the code, and puts the choices to the person. The
`egm-review-loop` skill gives the loop its shape. This is how it goes on a code diff in tern.

The rules below come from one branch of about 14k changed lines read in three rounds by 30
reviewers. No round was clean. After the first, no reviewer found a behaviour of the spec
missing: every Blocker of rounds two and three was a comment or a document saying what the
code did not, much of it written by the round before, and the behaviour they found was an
edge of a rule, rated Major.

## Before the first round

1. **Areas.** Cut the branch's changed files into areas a reviewer can hold: 1k to 4k changed
   lines, one subsystem each, a document with the code it describes. Write the cut as an areas
   file in the run's folder (the format is in the header of
   `scripts/spec-run/review-targets.py`). Done when the script takes every changed path.
2. **Settled.** Start `settled.md` in the run's folder: every decision already made to leave
   something as it is, numbered. It is the coordinator's; no reviewer is shown it.

## A round

1. **Targets.** `scripts/spec-run/review-targets.py --areas <file> --out <round folder>`, at
   the start of every round: a target is the branch as it is then.
2. **Reviewers.** One task per reviewer and area, from "The reviewer's task" below, all
   started at once. Which reviewers read which round:

   | Reviewer | Its standard | Round 1 | Later rounds |
   | --- | --- | --- | --- |
   | design (`egm:egm-design`) | the spec's parts that name the area | every area | every area the last fixes changed |
   | codebase details (`egm:egm-codebase-details`) | `CODING_STANDARDS.md` and what it lists | every area | areas where the last fixes changed logic |
   | zoom out (`egm:egm-zoom-out`) | its own | every area | none |

   The model follows the area, not the round: the strongest model at high effort for design on
   an area of logic over 2k lines, one step down for a table-like area (a theme, a list of
   commands), a mid model for codebase details, the smallest for an area under 1k lines or of
   documents.
3. **Reports, whole.** Give each reviewer a description that starts with the round's tag
   (`EGM r2 design area A`); `scripts/spec-run/save-agent-reports.py <round folder>/reports
   --match 'EGM r2'` then writes every report out of the session log. Done when the count it
   prints is the count of reviewers started.
4. **Adjudicate.** Take each Blocker and Major to the code before it goes in the round's
   report. Each finding ends as one of:
   - **settled**: `settled.md` already decides it, and the finding brings no fact that
     decision lacked;
   - **fix**: it is right and inside the spec;
   - **decline**: it is wrong, or it is taste; say which, in a line;
   - **follow-up**: it is right and outside the spec: an issue labelled `needs-triage`, named
     in the pull request under its known limits;
   - **for the person**: fixing it changes what the spec decided.

   A finding about what code does when it runs is a **claim**: a reviewer reads and runs
   nothing. Its fixer writes the test first; a test that passes on the old code closes the
   finding with no change. (Three reviewers once agreed, from reading gpui's key parser, that a
   test helper could not type a hyphen. It could.)

   A recommendation to move, rename or merge code is checked against `settled.md` first. Code
   moved on one round's advice and named again by the next round stays where it is, and the
   entry says so. (One module was moved twice in two rounds.)
5. **The person chooses** from the round's report, as the skill has it. Every decision taken
   is appended to `settled.md`.
6. **Fix.** One fixer per group of findings, each owning files no other fixer touches:
   `docs/agents/spec-run.md`, "A fix round".

## When the loop ends

- After a round whose fixes changed no logic: its findings were statements (a comment or a
  document that says what the code does not) and shape (names, duplication, where a test
  lives). Those fixes are read by the coordinator, and the loop is closed.
- After the third round, whatever it found. A fourth reads the third's new sentences.
- The loop closes **by decision**, and the pull request says so: how many rounds, that it did
  not converge, and where each open finding went (fixed, a known limit, an issue).

**The last round's fixes have no reviewer after them.** Their fixers are told so: do what the
finding says and nothing beside it; stop a finding that needs more than its entry describes
(a new type, a signature other files call) and report what it would take. The coordinator
reads every line of those diffs before merging, and the pull request says who read them. (A
last-round fix that made a list pick its row by id dropped the guard for a row whose Tab had
closed; only that read found it.)

## The reviewer's task

Nothing of the coordinator's view goes into a task: no earlier finding, no settled list, no
hint of what to expect. A reviewer has no shell, so every path it needs is written out.

```
Mode: REVIEW

Target document: <round folder>/area-<X>.diff (full file).
The target is a code diff, not prose: every change a branch makes, against its base, to one
area of a Rust desktop app (tern, an SSH terminal for macOS). The area: <one or two sentences
on what the area's code is for>. Review the change it shows as the design under review. The
code it changes is in the checkout named below, where you can read any file in full.

Target Standard: <run folder>/spec.md
It is the spec this branch implements. For this area the code must do what these parts say:
<the user stories, the decisions and the out-of-scope lines that name the area>. Treat each
requirement there as a core question the change must answer: is it met, met wrongly, or
missing; and what does the change do that the spec did not ask for.

Goldfish context (reading list):
- The checkout the diff was taken from: <integration worktree> (source in crates/tern/src).
  Read a file there wherever a hunk alone does not tell you what the code does or who calls it.
- In that checkout: GLOSSARY.md, CRAFT.md, docs/testing.md and docs/ui.md.
- gpui's source, for what a gpui call does: <what `scripts/dep-src.sh gpui` prints>

Stress-test the change for behaviour that is wrong or unsafe in a case the spec names or
implies, for a rule applied in one place and not in another, and for a test that would stay
green with the behaviour broken.

Report per your persona's Output Format for Mode REVIEW: for each finding the severity
(Blocker | Major | Nit), the affected scope (source file and function or type, and the diff's
line range), the finding and your recommendation. Report only what you can show from a file
you read; you cannot run code. End with one line saying what you read in full and what you
only skimmed.
```

For codebase details, two paragraphs change:

```
Target Standard: <integration worktree>/CODING_STANDARDS.md and the documents it lists as what
a review reads, all in that checkout. It also says what tooling already enforces, which is not
yours to report, and what is left to a reviewer's judgement.

Here the document is the diff itself. Audit the changed code against the Target Standard.
Verify that what the diff's comments and doc comments, and the rows of <the documents the area
changes>, say about the code is what the code does: a statement the source does not bear out
is a Blocker, as your persona says. Audit test infrastructure as strictly as shipped code.
```

(the second replaces the "Stress-test" paragraph, and the spec moves into the reading list.)
Zoom out takes the first template with its own standard and no spec parts.
