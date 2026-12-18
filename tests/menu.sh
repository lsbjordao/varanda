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
