#!/bin/bash
set -eu
cd "$(dirname "$0")"
unset TMUX
socket="varanda-test-$$-$RANDOM"
testmux() { tmux -L "$socket" -f /dev/null "$@"; }
testmux new-session -d -s test -x 120 -y 36 -c "$PWD"
trap 'testmux kill-server 2>/dev/null || true' EXIT
testmux source-file - < src/toolbar.conf
testmux list-keys -T root MouseDown1StatusRight | grep -q run-shell
testmux split-window -h -c '#{pane_current_path}'
testmux split-window -v -c '#{pane_current_path}'
test "$(testmux display-message -p '#{window_panes}')" = 3
echo "Toolbar loaded and three panes created."
tmp=$(mktemp -d)
trap 'testmux kill-server 2>/dev/null || true; rm -rf -- "$tmp"' EXIT
for label in ICC Docs ICC; do
  printf 'echo %s\nexit\n' "$label" | HOME="$tmp" HISTFILE="$tmp/$label" bash --rcfile "$PWD/src/terminal.bash" -i > /dev/null 2>&1
done
test "$(grep -cx 'echo ICC' "$tmp/ICC")" = 2
! grep -q Docs "$tmp/ICC" || exit 1
! grep -q ICC "$tmp/Docs" || exit 1
echo "Bash histories are separate."
