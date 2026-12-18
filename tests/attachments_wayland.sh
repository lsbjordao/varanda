#!/bin/bash
# Run only inside a fresh headless compositor. Never write to the desktop clipboard.
set -euo pipefail
ulimit -c 0
if [[ ${1:-} != --inside ]]; then
    private=$(mktemp -d)
    trap 'rm -rf -- "$private"' EXIT
    env -i PATH="$PATH" LD_LIBRARY_PATH="${LD_LIBRARY_PATH:-}" LANG=C.UTF-8 \
        HOME="$private" XDG_RUNTIME_DIR="$private" TMUX_TMPDIR="$private" \
        WLR_BACKENDS=headless WLR_RENDERER=pixman GDK_BACKEND=wayland \
        GSETTINGS_BACKEND=memory NO_AT_BRIDGE=1 \
        timeout -k 3 20 cage -- /bin/bash "$0" --inside "$(realpath "$1")"
    test -f "$private/passed"
    exit
fi
[[ $WLR_BACKENDS == headless && $HOME == "$XDG_RUNTIME_DIR" && -S "$HOME/$WAYLAND_DISPLAY" ]]
cd "$HOME"
wtype -s 16000 -k Shift_L &
keyboard=$!
sleep .3
mux() { tmux -L varanda -f /dev/null "$@"; }
pane=$(mux new-session -d -P -F '#{pane_id}' bash --norc -i)
trap 'kill "$keyboard" 2>/dev/null || true; mux kill-server' EXIT
mux set-option -pt "$pane" @uid desk
mux set-option -pt "$pane" @label Desk
"$2" attachments open "$pane" &
pid=$!
sleep 1
for i in 1 2; do
    /usr/bin/python3 - "$i" <<'PY'
import gi, sys
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
pix = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, False, 8, 96, 96)
pix.fill(0x12cd45ff + int(sys.argv[1]) * 0x0a000000)
pix.savev("shot.png", "png", [], [])
PY
    wl-copy --foreground -t image/png <shot.png &
    copy=$!
    sleep .3
    wtype -M ctrl -k v -m ctrl
    sleep .6
    test "$(find .cache/varanda/attachments/desk -name 'capture-*.png' | wc -l)" = "$i"
done
wtype -k Escape
wait "$pid"
wl-paste -n -t image/png | cmp - shot.png
kill "$copy"
wait "$copy" || true
touch passed
echo "Wayland cumulative paste and clipboard preservation passed."
