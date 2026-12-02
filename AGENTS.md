# tern

- Rules every change is held to, and the scripts that enforce them: `CRAFT.md`.
- Gates: `scripts/gates.sh` runs them by hand, one line each. `scripts/hooks/pre-commit` checks
  formatting and the craft rules in seconds; `scripts/hooks/pre-push` runs what CI runs, and
  `scripts/gates.sh --as-push` runs the same without pushing. Wire both hooks once per clone
  with `git config core.hooksPath scripts/hooks`.
- What a review holds code to: `CODING_STANDARDS.md`.
- Testing: how tests are judged, scoped, and mutated: `docs/testing.md`.
- UI changes are checked by eye (`docs/testing.md` § 5): `scripts/dev-check.sh` runs a debug
  build as its own app (bundle id `dev.tern.check`) against a seeded config and a local demo SSH
  server (`agent-shot <out.png>` captures an Agent Decision card in one step); its header lists
  what it sets up.
- Local install & MCP smoke: `scripts/install-local.sh` builds, preserves `"tern local"` signing,
  replaces `/Applications/tern.app`, verifies `tools/list`, and lists stale `tern mcp` PIDs;
  `scripts/mcp-smoke.py` probes `tern mcp` over stdio with `TERN_LOG=info` stderr logs.
- Memory and frame budgets, and how to measure them: `docs/perf.md`.
- Releases: `RELEASING.md`.
- Remotes: `fork` (itskamol/tern) is where `main` is pushed; `origin` (your-moon/tern) is upstream.
- CI does not run on the fork, so a red check there says nothing: before merging a pull request,
  `scripts/check-merge.sh <number>` runs the push gates on the merged tree.

## Agent skills

### Issue tracker

GitHub Issues on itskamol/tern (not upstream your-moon/tern). See `docs/agents/issue-tracker.md`.

### Triage labels

The five default roles, each label named as its role. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.

### Spec runs

A spec's tickets built on one integration branch, one implementer per ticket: the scripts, the
brief and the working agreement. See `docs/agents/spec-run.md`.

### Review loop

A large branch read by fresh reviewers, by area, in rounds: the areas, the reviewer's task, what
the coordinator does with a finding, when the loop ends. See `docs/agents/review-loop.md`.

### Worktrees

A new worktree builds cold unless `scripts/worktree-build.sh seed` runs in it first; `drop`
removes its build directory with it.
