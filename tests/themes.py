"""Themes on an isolated tmux 3.4 server: CLI, reload and the live popup."""

import os
import pty
import select
import subprocess as sp
import sys
import tempfile
import termios
import time
from pathlib import Path

binary = str(Path(sys.argv[1]).resolve(strict=True))


def tm(*args):
    return sp.check_output(
        ["tmux", "-L", "varanda", "-f", "/dev/null", *args], env=env, text=True, timeout=5
    ).strip()


def v(*args, ok=True):
    p = sp.run([binary, *args], env=env, capture_output=True, text=True, timeout=10)
    assert (p.returncode == 0) == ok, (args, p.stdout, p.stderr)
    return p.stdout


def opt(name):
    return tm("show-options", "-gv", name)


def wait(condition, what):
    for _ in range(150):
        if condition():
            return
        drain()
        time.sleep(0.04)
    raise AssertionError("Timeout: " + what)


def drain():
    while select.select([master], [], [], 0)[0]:
        try:
            os.read(master, 65536)
        except OSError:
            return


def saved(name):
    f = root / ".config/varanda" / name
    return f.read_text().strip() if f.exists() else None


def popup_open():
    """This test's own picker: the binary, for the current client's tty."""
    wanted = f"{binary} themes pick {tty}"
    return any(
        l.strip() == wanted
        for l in sp.run(["ps", "-eo", "stat=,args="], capture_output=True, text=True).stdout.splitlines()
        if not l.startswith("Z")
        for l in [l.split(None, 1)[1] if len(l.split(None, 1)) == 2 else ""]
    )


def menu_themes(who=None):
    """Menu + → Themes… over an attached client, as the toolbar does."""
    (root / "answers").write_text("Themes…\n")
    proc = sp.Popen([binary, "menu", pane, str((who or client).pid)], env=env)
    wait(popup_open, "popup")
    time.sleep(0.3)
    return proc


def attach(rows, cols):
    global master
    master, slave = pty.openpty()
    os.set_blocking(master, False)
    termios.tcsetwinsize(slave, (rows, cols))
    proc = sp.Popen(["tmux", "-L", "varanda", "-f", "/dev/null", "attach", "-t", "Desk"],
                    env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    global tty
    wait(lambda: str(cols) in tm("list-clients", "-F", "#{client_width}").split(), "client")
    tty = next(l.split()[1] for l in tm("list-clients", "-F", "#{client_width} #{client_tty}").splitlines()
               if l.split()[0] == str(cols))
    return proc


def popup_closed():
    return not popup_open()


def key(data):
    os.write(master, data)
    time.sleep(0.25)


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    env = {
        "HOME": tmp,
        "XDG_RUNTIME_DIR": tmp,
        "TMUX_TMPDIR": tmp,
        "PATH": tmp + ":/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "TERM": "xterm-256color",
        "SHELL": "/bin/bash",
    }
    (root / "zenity").write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$HOME/dialog"\nhead -n1 "$HOME/answers"\n')
    (root / "zenity").chmod(0o700)
    try:
        pane = tm("new-session", "-d", "-s", "Desk", "-x", "120", "-y", "36", "-P", "-F", "#{pane_id}", "-c", tmp)
        tm("set-option", "-pt", pane, "@uid", "id0")
        tm("set-option", "-pt", pane, "@label", "Shell")
        v("--reload")
        assert opt("status-style") == "bg=#192532,fg=#dce7ed"
        assert opt("@varanda_accent") == "#87dec1" and opt("pane-border-style") == "fg=#40516a"
        assert "Theme: varanda · dividers: lines · colour: theme" in v("themes", "status")
        print("The default theme is the original look.")

        v("themes", "nord")
        assert opt("status-style") == "bg=#2e3440,fg=#d8dee9" and opt("@varanda_accent") == "#88c0d0"
        assert tm("display-message", "-p", "-t", pane, "#{E:status-left}").startswith("#[bg=#88c0d0")
        v("borders", "gutter")
        v("borders", "color", "amber")
        assert opt("pane-border-style") == "fg=#d4a23a,bg=#272c36", opt("pane-border-style")
        assert opt("pane-active-border-style") == "fg=#88c0d0,bg=#272c36"
        v("--reload")
        assert opt("status-style") == "bg=#2e3440,fg=#d8dee9"
        assert opt("pane-border-style") == "fg=#d4a23a,bg=#272c36"
        assert (saved("theme"), saved("borders"), saved("border-color")) == ("nord", "gutter", "amber")
        assert "* amber" in v("borders", "color", "list")
        # The light theme takes the darker variant of a divider colour.
        v("themes", "light")
        v("borders", "color", "blue")
        assert opt("pane-border-style") == "fg=#2f5fbf,bg=#eef2f5", opt("pane-border-style")
        assert "gray" not in v("borders", "color", "list")
        v("themes", "nope", ok=False)
        v("borders", "color", "nope", ok=False)
        v("themes", "varanda")
        v("borders", "lines")
        v("borders", "color", "theme")
        assert (saved("theme"), saved("borders"), saved("border-color")) == (None, None, None)
        assert opt("pane-border-style") == "fg=#40516a"
        print("CLI choices apply at once, survive a reload and reset to no files.")

        client = attach(36, 120)

        # Arrows preview live; Esc puts the old theme back and saves nothing.
        proc = menu_themes()
        assert "Themes…" in (root / "dialog").read_text()
        key(b"\x1b[B")
        wait(lambda: opt("status-style") == "bg=#2e3440,fg=#d8dee9", "live theme")
        key(b"\t")
        key(b"\x1b[B")
        wait(lambda: "#{?pane_active" in opt("pane-border-format"), "live shape")
        key(b"\t")
        key(b"\x1b[B\x1b[B")
        wait(lambda: opt("pane-border-style").startswith("fg=#3fb6a8"), "live colour")
        key(b"\x1b")
        wait(lambda: opt("status-style") == "bg=#192532,fg=#dce7ed", "undo")
        proc.wait(timeout=5)
        assert opt("pane-border-style") == "fg=#40516a" and saved("theme") is None
        print("The popup previews live and Esc undoes.")

        # Enter keeps the previewed choice for every later reload.
        proc = menu_themes()
        key(b"\x1b[B\x1b[B")
        key(b"\r")
        proc.wait(timeout=5)
        wait(lambda: opt("status-style") == "bg=#282a36,fg=#f8f8f2", "dracula")
        assert saved("theme") == "dracula"
        v("--reload")
        assert opt("@varanda_accent") == "#bd93f9"
        print("Enter keeps the theme.")

        # Closing the terminal mid-preview puts the saved theme back.
        proc = menu_themes()
        key(b"\x1b[B")
        wait(lambda: opt("status-style") == "bg=#282828,fg=#ebdbb2", "gruvbox preview")
        client.kill()
        wait(lambda: opt("status-style") == "bg=#282a36,fg=#f8f8f2", "revert after hangup")
        wait(popup_closed, "picker exits after hangup")
        print("A closed terminal undoes the preview.")

        # A narrow window shows one list at a time; q undoes.
        client = attach(20, 60)
        proc = menu_themes()
        key(b"\x1b[B")
        wait(lambda: opt("status-style") == "bg=#282828,fg=#ebdbb2", "narrow preview")
        key(b"q")
        proc.wait(timeout=5)
        wait(lambda: opt("status-style") == "bg=#282a36,fg=#f8f8f2", "q undo")
        print("A narrow window gets the one-list layout.")

        # A detached client mid-preview also undoes it and ends the picker.
        proc = menu_themes()
        key(b"\x1b[B")
        wait(lambda: opt("status-style") == "bg=#282828,fg=#ebdbb2", "preview before detach")
        tm("detach-client", "-s", "=Desk")
        wait(lambda: opt("status-style") == "bg=#282a36,fg=#f8f8f2", "revert after detach")
        wait(popup_closed, "picker exits after detach")
        print("A detached client undoes the preview.")

        # Too small for the popup: a clear error, nothing changes.
        client = attach(10, 36)
        (root / "answers").write_text("Themes…\n")
        p = sp.run([binary, "menu", pane, str(client.pid)], env=env, capture_output=True, text=True, timeout=10)
        assert p.returncode == 1 and "too small for Themes" in p.stderr, p.stderr
        print("A tiny window gets a clear message.")
    finally:
        sp.run(["tmux", "-L", "varanda", "-f", "/dev/null", "kill-server"], env=env, capture_output=True)
