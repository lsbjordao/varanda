#!/usr/bin/env bash
# Run independent launcher processes against the same workspace.
set -eu
bin=${1:-target/debug/varanda}
tmp=$(mktemp -d)
export HOME="$tmp" PATH="$tmp/bin:$PATH"
cleanup() {
    touch "$tmp/release"
    wait || true
    rm -rf -- "$tmp"
}
trap cleanup EXIT
mkdir "$tmp/bin"
cat > "$tmp/bin/tmux" <<'STUB'
#!/bin/bash
case "$8" in
    %1|%2) echo One ;;
    %3) echo Two ;;
    *) exit 2 ;;
esac
STUB
cat > "$tmp/bin/zenity" <<'STUB'
#!/bin/bash
echo "$*" >> "$HOME/dialogs"
if [[ ${HOLD:-} == yes ]]; then
    touch "$HOME/open"
    for i in {1..500}; do
        [[ -e "$HOME/release" ]] && exit 1
        sleep 0.02
    done
    exit 2
fi
exit 1
STUB
chmod +x "$tmp/bin/"*
HOLD=yes "$bin" menu %1 &
first=$!
for i in {1..200}; do
    [[ -e "$HOME/open" ]] && break
    sleep 0.02
done
test -e "$HOME/open"
for pane in %1 %2 %1 %2; do
    "$bin" menu "$pane"
done
echo "Dialogs after five clicks: $(wc -l < "$HOME/dialogs")"
test "$(wc -l < "$HOME/dialogs")" -eq 1
"$bin" menu %3
test "$(wc -l < "$HOME/dialogs")" -eq 2
touch "$HOME/release"
wait "$first"
"$bin" menu %2
test "$(wc -l < "$HOME/dialogs")" -eq 3
echo "Workspace isolation and reopening after cancellation passed."

# Some Zenity versions reject custom button labels in the folder picker.
cat > "$tmp/bin/zenity" <<'STUB'
#!/bin/bash
case "$1" in
    --list)
        if [[ $2 == --title="Access Git" ]]; then
            printf '%s\n' "$@" > "$HOME/choices"
            [[ -n ${CHOICE:-} ]] || exit 1
            echo "$CHOICE"
        else
            echo "$ACTION"
        fi ;;
    --error) printf '%s\n' "$@" > "$HOME/error" ;;
    --file-selection|--entry)
        for arg; do
            case "$arg" in
                --ok-label*|--cancel-label*) exit 2 ;;
            esac
        done
        if [[ "$1" == --file-selection ]]; then echo "$HOME"; else echo Shell; fi ;;
    *) exit 2 ;;
esac
STUB
cat > "$tmp/bin/tmux" <<'STUB'
#!/bin/bash
case "$5" in
    display-message)
        case "$9" in
            '#{session_name}') echo One ;;
            '#{pane_current_path}') [[ "$8" == %1 ]] && echo "$PANE_DIR" ;;
            *) echo abcd,80x24,0,0,1 ;;
        esac ;;
    split-window) echo "$6" >> "$HOME/splits"; echo %4 ;;
    set-option) exit 0 ;;
    list-panes) printf 'aa\tShell\t1\tbash\t/\n' ;;
    list-windows) printf '1\t\t@1\n' ;;
    *) exit 2 ;;
esac
STUB
ACTION="New terminal on the right" "$bin" menu %1
ACTION="New terminal below" "$bin" menu %1
test "$(cat "$HOME/splits")" = $'-h\n-v'
echo "Horizontal and vertical splits passed with restricted Zenity options."

# Every Git TUI must follow the selected pane even if tmux inherited another repo.
repo="$tmp/Project café ' \$(touch wrong)"
mkdir -p "$repo/src"
git init -q "$repo"
ln -s "$(command -v git)" "$tmp/bin/git"
export PANE_DIR="$repo/src" TMUX=fake TMUX_PANE=%9 GIT_DIR="$tmp/other.git"
export ACTION="Access Git (Ctrl+B then Shift+G)"
if PATH="$tmp/bin" "$bin" menu %1; then exit 1; fi
grep -q 'Install GitUI' "$tmp/error"
cat > "$tmp/bin/gitui" <<'STUB'
#!/bin/bash
[[ -z ${TMUX-}${TMUX_PANE-}${GIT_DIR-} && $# == 2 && $2 == "$PWD" ]] || exit 1
printf '%s %s %s\n' "${0##*/}" "$1" "$PWD" > "$HOME/opened"
STUB
chmod +x "$tmp/bin/gitui"
if PATH="$tmp/bin" "$bin" git %1; then exit 1; fi
grep -q 'No supported terminal' "$tmp/error"
cat > "$tmp/bin/x-terminal-emulator" <<'STUB'
#!/bin/bash
[[ $1 == -e ]] || exit 1
shift
exec "$@"
STUB
chmod +x "$tmp/bin/x-terminal-emulator"
check_launch() {
    CHOICE="${3:-}" PATH="$tmp/bin" "$bin" "$1" %1
    for i in {1..100}; do
        [[ -s "$tmp/opened" ]] && break
        sleep 0.02
    done
    test "$(cat "$tmp/opened")" = "$2 $repo"
    rm "$tmp/opened"
}
for mode in menu git; do
    check_launch "$mode" "gitui -d"
done
test ! -e "$tmp/choices"
ln -s gitui "$tmp/bin/lazygit"
check_launch menu "lazygit --path" Lazygit
test "$(tail -2 "$tmp/choices")" = $'GitUI\nLazygit'
! grep -qx Tig "$tmp/choices" || exit 1
ln -s gitui "$tmp/bin/tig"
check_launch git "tig -C" Tig
test "$(tail -3 "$tmp/choices")" = $'GitUI\nLazygit\nTig'
check_launch menu "gitui -d" GitUI
# Cancel and unexpected dialog output must not launch anything.
CHOICE="" PATH="$tmp/bin" "$bin" git %1
CHOICE="/bin/sh" PATH="$tmp/bin" "$bin" menu %1
test ! -e "$tmp/opened"
echo "Menu and shortcut select installed Git TUIs and skip the picker for one option."
if PANE_DIR="$tmp" PATH="$tmp/bin" "$bin" git %1; then exit 1; fi
grep -q 'Cannot open a Git working tree' "$tmp/error"
test ! -e "$tmp/opened"
test ! -e "$repo/wrong"
echo "Access Git uses the pane's repository and reports missing tools and non-repositories."
