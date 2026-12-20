#!/usr/bin/env bash
# Replace the executable while the workspace picker is still open.
set -eu
unset TMUX ZELLIJ
bin=${1:-target/debug/varanda}
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/bin" "$tmp/home"
export HOME="$tmp/home" PATH="$tmp/bin:$PATH"
export APP="$tmp/Varanda café ' #1"
cp "$bin" "$APP"
cp "$bin" "$APP.next"
cat > "$tmp/bin/zenity" <<'STUB'
#!/bin/bash
[[ "$1" == --list && ! -e "$HOME/swapped" ]] || exit 1
touch "$HOME/swapped"
mv "$APP.next" "$APP"
echo Desk
STUB
cat > "$tmp/bin/tmux" <<'STUB'
#!/bin/bash
case "$5" in
    list-sessions) echo 'Desk 1 0' ;;
    set-environment) printf '%s' "$8" > "$HOME/$7" ;;
    run-shell) exit 0 ;;
    source-file) cat > "$HOME/bar" ;;
    attach-session) touch "$HOME/attached" ;;
    display-message) echo 'abcd,80x24,0,0,1' ;;
    list-panes) printf 'aa\tDesk\t1\tbash\t/\n' ;;
    list-windows) printf '1\t\t@1\n' ;;
    *) exit 2 ;;
esac
STUB
chmod +x "$tmp/bin/"*
"$APP" --init >/dev/null
touch "$HOME/.config/varanda/chime"
"$APP"
test -e "$HOME/attached"
test "$(cat "$HOME/VARANDA_BIN")" = "$APP"
test "$(cat "$HOME/VARANDA_CHIME_BIN")" = "$APP"
grep -Fq '"$VARANDA_BIN" menu' "$HOME/bar"
test -s "$HOME/.config/varanda/workspaces/Desk.workspace"
echo "The picker kept the original path across a binary replacement."
