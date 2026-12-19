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
    --list) echo "$ACTION" ;;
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
        if [[ "$9" == '#{session_name}' ]]; then echo One; else echo abcd,80x24,0,0,1; fi ;;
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
