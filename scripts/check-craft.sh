#!/usr/bin/env bash
# Mechanical craft gates that clippy cannot express.
set -euo pipefail
cd "$(dirname "$0")/.."
fail=0

# 1. No god-files: production .rs files stay under 800 lines.
touched=$(git diff --name-only "$(git merge-base HEAD main 2>/dev/null || echo HEAD)" 2>/dev/null || true)
while read -r n f; do
  [[ "$f" == "total" ]] && continue
  if (( n > 800 )); then echo "file too long ($n > 800): $f"; fail=1; fi
  # A warning, not a failure, and only for a file this change touches: the next addition is
  # the one that has to split it, so the split is better planned now.
  if (( n > 750 && n <= 800 )) && grep -qxF "$f" <<< "$touched"; then
    echo "note: $f is at $n of 800 lines"
  fi
done < <(find crates -name '*.rs' -not -path '*/tests/*' -not -name '*_tests.rs' -print0 | xargs -0 wc -l)

# 2. Every file with copied code names its origin.
for f in $(grep -rl 'Adapted from' crates --include='*.rs' || true); do
  # The header may wrap: the license must appear within the first 5 lines.
  head -5 "$f" | tr '\n' ' ' | grep -q 'Adapted from .*(\(GPL\|MIT\|Apache\)' || { echo "bad attribution header: $f"; fail=1; }
done

# 3. Every crate opts into the workspace lints.
for c in crates/*/Cargo.toml; do
  grep -q '^\[lints\]' "$c" && grep -A1 '^\[lints\]' "$c" | grep -q 'workspace = true' \
    || { echo "missing [lints] workspace = true: $c"; fail=1; }
done

# 4. The workspace's own crates are pinned at the workspace version: a release bump that misses
#    one fails in cargo far from the cause.
ws=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
while read -r name pin; do
  [ "$pin" = "$ws" ] || { echo "$name is pinned at $pin, the workspace is at $ws (Cargo.toml)"; fail=1; }
done < <(sed -n 's/^\(tern-[a-z]*\) = { path = "[^"]*", version = "\([^"]*\)" }/\1 \2/p' Cargo.toml)

# 5. No unexplained or ticket-staged #[allow(dead_code)] in shipped code (above #[cfg(test)]).
#    An intentional RAII holder must state why in a comment on the same or preceding line and
#    never reference a ticket number (#123).
while IFS= read -r f; do
  if ! awk '
    /^[[:space:]]*#\[cfg\(test\)\]/ { exit }
    /#\[allow\(dead_code\)\]/ {
      if ($0 ~ /#[0-9]+/ || prev ~ /#[0-9]+/) {
        printf "ticket-staged allow(dead_code): %s:%d\n", FILENAME, NR
        bad = 1
      } else if ($0 !~ /\/\// && prev !~ /^[[:space:]]*\/\//) {
        printf "unexplained allow(dead_code): %s:%d\n", FILENAME, NR
        bad = 1
      }
    }
    { prev = $0 }
    END { exit bad }
  ' "$f"; then
    fail=1
  fi
done < <(find crates -name '*.rs' -not -path '*/tests/*' -not -name '*_tests.rs')

# 6-10. A test's wait on accept() is bounded, no test names the real home folder, a type
#    holding a secret does not derive Debug, the feature that seals cheaply (tern-vault's
#    `cheap-seals`) is turned on only by a dev-dependency, and no text colour is given an
#    opacity at a draw site: scripts/check-craft.py states each rule.
python3 scripts/check-craft.py || fail=1
# Rule 10 finds each break its samples mark, and no other (scripts/craft-fixtures/).
python3 scripts/check-craft.py --self-test || fail=1

exit $fail
