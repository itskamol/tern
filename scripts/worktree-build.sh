#!/usr/bin/env bash
# A worktree's build cache. .cargo/config.toml gives every checkout its own build directory,
# keyed on the checkout's path, so a new worktree would compile every dependency again.
#
#   scripts/worktree-build.sh seed [<checkout>]
#       Run in a new worktree before its first cargo command. Clones the build cache of the
#       primary checkout (or of <checkout>, when its code is closer to this worktree's) into
#       this worktree's build directory. Copy-on-write, so it takes seconds and no disk until
#       files change. Does nothing when this worktree already has a build. Seed while nothing
#       is building in the source checkout: a half-written file would be cloned as it is.
#   scripts/worktree-build.sh drop
#       Run in a worktree that is about to be removed. Deletes its build directory, which
#       `git worktree remove` leaves behind. Refused in the primary checkout.
#   scripts/worktree-build.sh where
#       Prints this checkout's build directory.
#
# scripts/cargo-trim.sh caps what the build directories hold over time; this script is for the
# moment a worktree is made or removed.
set -euo pipefail

build_dir() {
  (cd "$1" && cargo metadata -q --format-version 1 --no-deps) \
    | python3 -c 'import json, sys; d = json.load(sys.stdin); print(d.get("build_directory") or d["target_directory"])'
}

here=$(git rev-parse --show-toplevel)
primary=$(git worktree list --porcelain | sed -n '1s/^worktree //p')

case "${1:-}" in
  where)
    build_dir "$here"
    ;;
  seed)
    from=${2:-$primary}
    dst=$(build_dir "$here")
    src=$(build_dir "$from")
    if [ "$dst" = "$src" ]; then
      echo "worktree-build: $here builds into the source's own directory, nothing to seed"
    elif [ -d "$dst/debug/deps" ]; then
      echo "worktree-build: $dst already has a build, left alone"
    elif [ ! -d "$src/debug" ]; then
      echo "worktree-build: no build in $src to seed from, the first build here is a cold one"
    else
      mkdir -p "$dst"
      if [ "$(uname -s)" = Darwin ]; then
        cp -Rc "$src/debug" "$dst/debug"
      else
        cp -R --reflink=auto "$src/debug" "$dst/debug"
      fi
      echo "worktree-build: seeded $dst from $src"
    fi
    ;;
  drop)
    if [ "$here" = "$primary" ]; then
      echo "worktree-build: $here is the primary checkout, its build directory stays" >&2
      exit 1
    fi
    dst=$(build_dir "$here")
    if [ "$dst" = "$(build_dir "$primary")" ]; then
      echo "worktree-build: $dst is also the primary checkout's build directory, it stays" >&2
      exit 1
    fi
    # Only a directory cargo made is removed.
    if [ ! -d "$dst" ]; then
      echo "worktree-build: nothing at $dst"
    elif [ ! -e "$dst/CACHEDIR.TAG" ] && [ ! -d "$dst/debug" ] && [ ! -d "$dst/release" ]; then
      echo "worktree-build: $dst does not look like a cargo build directory, it stays" >&2
      exit 1
    elif [ -n "${WORKTREE_BUILD_DRY_RUN:-}" ]; then
      echo "worktree-build: would remove $dst"
    else
      rm -rf "$dst"
      echo "worktree-build: removed $dst"
    fi
    ;;
  *)
    sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'
    exit 2
    ;;
esac
