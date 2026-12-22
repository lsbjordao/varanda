#!/usr/bin/env bash
# Exercise the Explorer window on a private headless GTK display (broadwayd).
set -eu
cd "$(dirname "$0")/.."
bin=$(realpath "${1:-target/debug/varanda}")
tmp=$(mktemp -d)
cargo=${CARGO_HOME:-$HOME/.cargo} rustup=${RUSTUP_HOME:-$HOME/.rustup}
export XDG_RUNTIME_DIR="$tmp/run" GDK_BACKEND=broadway
export XDG_DATA_HOME="$tmp/data" GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1
export VARANDA_FILES_TEST="$tmp/project"
mkdir -m 700 "$tmp/run" "$tmp/project" "$tmp/bin"
# Stands in for the desktop's opener, so no real program starts.
cat > "$tmp/bin/xdg-open" <<EOF
#!/bin/sh
printf '%s\\n' "\$1" >> "$tmp/opened"
case \$1 in */refused) exit 3 ;; esac
EOF
chmod +x "$tmp/bin/xdg-open"
export PATH="$tmp/bin:$PATH"
# One display for each part: broadwayd can abort when a busy client leaves.
servers=()
# Fresh ports, because one just used stays busy for a minute.
port=$((20000 + RANDOM % 10000))
for n in 97 98; do
    broadwayd --address 127.0.0.1 --port "$((port + n))" ":$n" > "$tmp/log$n" 2>&1 &
    servers+=("$!")
done
trap 'kill "${servers[@]}" 2>/dev/null || true; rm -rf -- "$tmp"' EXIT
sleep 1
for server in "${servers[@]}"; do
    kill -0 "$server" || { cat "$tmp"/log*; exit 1; }
done
env -u DBUS_SESSION_BUS_ADDRESS HOME="$tmp" CARGO_HOME="$cargo" RUSTUP_HOME="$rustup" \
    BROADWAY_DISPLAY=:97 timeout 300 \
    cargo test window_follows_the_project -- --ignored --nocapture &
window=$!
export BROADWAY_DISPLAY=:98

# The real command: repository root, one window per project, own lifetime.
repo="$tmp/Project café ' \$(touch wrong)"
mkdir -p "$repo/sub"
git init -q "$repo"
export HOME="$tmp" TMUX_TMPDIR="$tmp"
unset TMUX TMUX_PANE
timeout 40 dbus-run-session -- bash -eu -s "$bin" "$repo" <<'INNER'
windows() { pgrep -f "^$1 files-window " || true; }
stop() { windows "$bin" | while read -r pid; do
    # Only this test's windows: other projects may be open on the desktop.
    if tr '\0' '\n' < "/proc/$pid/cmdline" | grep -qxF -- "$repo"; then echo "$pid"; fi
done; }
bin=$1 repo=$2
mux() { tmux -L varanda -f /dev/null "$@"; }
pane=$(mux new-session -d -P -F '#{pane_id}' -s One -c "$repo/sub" bash --norc)
trap 'mux kill-server 2>/dev/null || true; stop | xargs -r kill' EXIT
sleep .3
"$bin" files "$pane"
for _ in {1..50}; do [[ -n $(stop) ]] && break; sleep .1; done
sleep 1
first=$(stop)
test "$(wc -w <<< "$first")" = 1
"$bin" files "$pane"
sleep 1.5
test "$(stop)" = "$first"
mux kill-server
sleep .5
test "$(stop)" = "$first"
test ! -e "$repo/wrong"
echo "Explorer opens the pane's repository once and outlives the workspace."
INNER
wait "$window"
