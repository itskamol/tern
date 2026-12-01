#!/usr/bin/env bash
# A crash smoke of the real debug app: starts it through a set of keys scripts and says, for
# each, whether it stayed up (or quit, where it should) and whether it logged a panic.
#
#   scripts/smoke.sh
#
# What a pass means: the app starts, takes the keys and clicks of each scenario, and neither
# dies nor panics on the way. Nothing looks at the screen. A click is sent to a window point
# and is not checked to have landed on what it was aimed at, so a scenario can pass without
# reaching its screen. What a change looks like is still checked by eye (docs/testing.md § 5).
#
# It builds and seeds through scripts/dev-check.sh and uses that app, its configuration under
# target/dev-check/ and its ports: run neither while the other runs. Windows open on screen
# for about two minutes. Logs: target/smoke/<scenario>.log.
set -uo pipefail
cd "$(dirname "$0")/.."
out=target/smoke
rm -rf "$out"
mkdir -p "$out"
trap 'scripts/dev-check.sh stop >/dev/null 2>&1' EXIT

# Build, seed the default configuration, start the demo servers (this launches once, too).
if ! scripts/dev-check.sh --fresh >"$out/dev-check.out" 2>&1; then
  echo "smoke: dev-check did not start"
  tail -20 "$out/dev-check.out"
  exit 1
fi
sleep 4
app=$PWD/target/dev-check/TernDev.app/Contents/MacOS/tern
base=$PWD/target/dev-check/config
pkill -f "$app" 2>/dev/null
sleep 1

# A second configuration with MCP on, where closing the window leaves tern running.
agent=$PWD/target/dev-check/smoke-agent
rm -rf "$agent"
mkdir -p "$agent"
printf '{"appearance":"dark","reopenTabs":true,"showStatusLine":true}\n' >"$agent/settings.json"
printf '{"version":1,"enabled":true,"paused":false}\n' >"$agent/agents.json"
chmod 600 "$agent/agents.json"
printf '{"version":1,"connections":[{"name":"demo","host":"127.0.0.1","port":2299,"user":"test"}]}\n' >"$agent/hosts.json"
printf '{"tabs":[{"kind":"ssh","alias":"demo"}],"active":0}\n' >"$agent/tabs.json"

fail=0
# run <name> <config folder> <seconds to stay up> <keys script> [alive|gone]
run() {
  local name=$1 cfg=$2 secs=$3 keys=$4 expect=${5:-alive}
  rm -f "$cfg/tern.lock"
  TERN_CONFIG_DIR="$cfg" TERN_KNOWN_HOSTS="$(dirname "$cfg")/known_hosts" TERN_DEV_WINDOW=1100x700 \
    TERN_DEV_WINDOW_AT=80,80 TERN_DEV_KEYS="$keys" TERN_LOG=info "$app" >"$out/$name.log" 2>&1 &
  local pid=$!
  sleep "$secs"
  local state=gone
  kill -0 "$pid" 2>/dev/null && state=alive
  local panics errors
  panics=$(grep -c -i "panicked\|fatal runtime error" "$out/$name.log")
  errors=$(grep -c '"level":"ERROR"' "$out/$name.log")
  local verdict=ok
  [ "$state" = "$expect" ] || verdict=FAIL
  [ "$panics" = 0 ] || verdict=FAIL
  [ "$verdict" = ok ] || fail=1
  printf '%-16s %-5s %s (expected %s), panics=%s, logged errors=%s\n' \
    "$name" "$verdict" "$state" "$expect" "$panics" "$errors"
  { kill "$pid"; sleep 1; kill -9 "$pid"; wait "$pid"; } 2>/dev/null
}

run start           "$base"   7 "sleep-1500"
run settings-pages  "$base"   9 "cmd-, sleep-600 down sleep-300 down sleep-300 down sleep-300 down sleep-300 down sleep-300 escape sleep-300"
run history         "$base"   8 "sleep-500 cmd-r sleep-600 down sleep-300 escape sleep-300"
run failed-open     "$base"   8 "cmd-k sleep-300 type:deploy@example.com:notaport sleep-200 enter sleep-1500"
run files-tab       "$base"  10 "cmd-w cmd-w alt-cmd-o sleep-1500 click:626,91 sleep-600 click:626,91 sleep-400"
run files-panel     "$base"  12 "enter sleep-800 type:hunter2 enter sleep-1500 shift-cmd-o sleep-1500 click:950,200 shift-down shift-down sleep-400 click:1016,132 sleep-300 type:reports sleep-300 escape"
run theme-picker    "$base"   9 "cmd-, sleep-400 click:880,260 sleep-400 down down sleep-400 escape sleep-300"
run import-sheet    "$base"   9 "sleep-600 cmd-, sleep-400 click:120,175 sleep-400 click:780,105 sleep-800 escape sleep-300"
run sync-page       "$base"   8 "sleep-1500 click:60,675 sleep-1500"
run resident-reopen "$agent" 12 "sleep-1000 close-window sleep-2500 agent-menu:Open_Tern sleep-2500"
run close-quits     "$base"   8 "sleep-1000 close-window sleep-2000" gone
echo "logs: $out"
exit "$fail"
