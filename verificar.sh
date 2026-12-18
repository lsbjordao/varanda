#!/bin/bash
set -eu
cd "$(dirname "$0")"
unset TMUX
socket="varanda-teste-$$-$RANDOM"
testmux() { tmux -L "$socket" -f /dev/null "$@"; }
testmux new-session -d -s teste -x 120 -y 36 -c "$PWD"
trap 'testmux kill-server 2>/dev/null || true' EXIT
testmux source-file - < src/barra.conf
testmux list-keys -T root MouseDown1StatusRight | grep -q run-shell
testmux split-window -h -c '#{pane_current_path}'
testmux split-window -v -c '#{pane_current_path}'
test "$(testmux display-message -p '#{window_panes}')" = 3
echo "Barra carregada e três painéis criados no servidor de teste."
tmp=$(mktemp -d)
trap 'testmux kill-server 2>/dev/null || true; rm -rf -- "$tmp"' EXIT
for nome in ICC Lista ICC; do
  printf 'echo %s\nexit\n' "$nome" | HOME="$tmp" HISTFILE="$tmp/$nome" bash --rcfile "$PWD/src/terminal.bash" -i > /dev/null 2>&1
done
test "$(grep -cx 'echo ICC' "$tmp/ICC")" = 2
! grep -q Lista "$tmp/ICC" || exit 1
! grep -q ICC "$tmp/Lista" || exit 1
echo "Históricos do Bash separados."
