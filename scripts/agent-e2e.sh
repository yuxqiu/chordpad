#!/usr/bin/env bash
# End-to-end check of chordpad-agent without niri or a touchpad:
#   - headless sway provides zwp_virtual_keyboard_v1 and a focused wev window,
#   - a fake niri IPC socket reports a focused window with app_id "firefox",
#   - a fake chordpadd socket sends "pinch3-in".
# Passes when wev sees ctrl+w pressed (the binding below) and nothing else.
#
# Usage: nix shell nixpkgs#sway nixpkgs#wev nixpkgs#socat nixpkgs#coreutils -c scripts/agent-e2e.sh
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
agent="$repo/target/debug/chordpad-agent"
[[ -x $agent ]] || { echo "build first: cargo build -p chordpad-agent" >&2; exit 2; }

# Sockets live under the runtime dir: their paths must fit sun_path (108 bytes).
work=$(mktemp -d -p "${XDG_RUNTIME_DIR:-/tmp}" agent-e2e.XXXX)
export XDG_RUNTIME_DIR=$work/runtime
mkdir -m 700 "$XDG_RUNTIME_DIR"
pids=()
cleanup() {
  # sway runs `exec` commands detached from itself, so wev is killed by its pid file.
  [[ -f $work/wev.pid ]] && pids+=("$(<"$work/wev.pid")")
  kill "${pids[@]}" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

cat >"$work/bindings.toml" <<'EOF'
[firefox]
pinch3-in = "ctrl+w"
EOF

# Waits in this script are bounds on failure, not tuning: each polls for the
# event it needs and fails the test if it never comes.
await() { # await <seconds> <description> <shell command>
  local seconds=$1 what=$2 command=$3
  timeout "$seconds" bash -c "until $command; do sleep 0.05; done" \
    || { echo "FAIL: $what"; cat "$work"/*.log; exit 1; }
}

# Fake niri: answer the EventStream request, report one focused window, stay open.
window='{"id":1,"title":"t","app_id":"firefox","pid":null,"workspace_id":null,"is_focused":true,"is_floating":false,"is_urgent":false,"layout":{"pos_in_scrolling_layout":null,"tile_size":[1.0,1.0],"window_size":[1,1],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]},"focus_timestamp":null}'
cat >"$work/niri.sh" <<EOF
read -r request
[ "\$request" = '"EventStream"' ] || exit 1
echo '{"Ok":"Handled"}'
echo '{"WindowsChanged":{"windows":[$window]}}'
exec sleep infinity
EOF
# niri-ipc half-closes after subscribing; -t keeps the connection open for
# longer than the test (socat's default is 0.5 s after the half-close).
socat -t 3600 "UNIX-LISTEN:$work/niri.sock" "EXEC:sh $work/niri.sh" & pids+=($!)

# Fake chordpadd: first a gesture this agent does not know (as a newer daemon
# might send), which it must skip, then the bound gesture until the test
# creates $work/stop. The agent ignores gestures that arrive before its focus
# thread has read niri's first event, so the test waits for a press instead
# of timing one.
cat >"$work/chordpadd.sh" <<EOF
echo pinch9-in
until [ -e "$work/stop" ]; do echo pinch3-in; sleep 0.1; done
EOF
socat "UNIX-LISTEN:$work/gestures.sock" "EXEC:sh $work/chordpadd.sh" & pids+=($!)

cat >"$work/wev.sh" <<EOF
echo \$\$ >"$work/wev.pid"
exec stdbuf -oL wev >"$work/wev.log" 2>&1
EOF
echo "exec sh $work/wev.sh" >"$work/sway.conf"
WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
  sway -c "$work/sway.conf" >"$work/sway.log" 2>&1 & pids+=($!)

await 10 "wev window never appeared under sway" "grep -q xdg_toplevel '$work/wev.log' 2>/dev/null"
display=$(cd "$XDG_RUNTIME_DIR" && ls wayland-* | grep -v lock | head -1)

# XKB_DEFAULT_OPTIONS would swap ctrl and alt if the agent's keymap read it.
WAYLAND_DISPLAY=$display NIRI_SOCKET=$work/niri.sock XKB_DEFAULT_OPTIONS=ctrl:swap_lalt_lctl \
  "$agent" --bindings "$work/bindings.toml" --socket "$work/gestures.sock" >"$work/agent.log" 2>&1 &
agent_pid=$!
pids+=("$agent_pid")
await 10 "wev never logged the release of w" \
  "grep -A1 'state: 0 (released)' '$work/wev.log' | grep -q 'sym: w '"

# The agent exits with an error when the fake chordpadd closes; that is expected.
touch "$work/stop"
# Bounded: an agent that outlives its gesture socket is a failure.
timeout 10 tail --pid="$agent_pid" -f /dev/null \
  || { echo "FAIL: agent did not exit after chordpadd closed"; cat "$work/agent.log"; exit 1; }
grep -q 'chordpadd closed the socket' "$work/agent.log" \
  || { echo "FAIL: agent stopped for another reason:"; cat "$work/agent.log"; exit 1; }
grep -q 'skipping unknown gesture "pinch9-in"' "$work/agent.log" \
  || { echo "FAIL: agent did not skip the unknown gesture:"; cat "$work/agent.log"; exit 1; }

# Each repeated gesture presses ctrl+w; anything else is a failure.
pressed=$(grep -A1 'key: .*state: 1 (pressed)' "$work/wev.log" | grep -o 'sym: [A-Za-z_]*' | tr '\n' ' ')
echo "wev saw pressed: ${pressed:-nothing}"
expected='sym: Control_L sym: w '
if [[ -n $pressed && -z ${pressed//"$expected"/} ]] && grep -q 'depressed: 00000004: Control' "$work/wev.log"; then
  echo "PASS: pinch3-in in firefox pressed ctrl+w"
else
  echo "FAIL: expected '$expected' with Control depressed"; cat "$work/wev.log"; exit 1
fi
