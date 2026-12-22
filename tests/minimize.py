"""Minimize and restore terminals on an isolated tmux 3.4 server.

Covers Menu +, the toolbar button, layout recovery, saving, reopening a saved
workspace through the picker, Close terminal and the last visible shell exiting.
"""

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
# Answers one dialog per line from $HOME/answers; CANCEL closes like Back.
ZENITY = r"""#!/bin/bash
n=$(ls "$HOME"/dialog.* 2>/dev/null | wc -l)
printf '%s\n' "$@" > "$HOME/dialog.$n"
answer=$(head -n1 "$HOME/answers"); sed -i 1d "$HOME/answers"
[ "$answer" = CANCEL ] && exit 1
echo "$answer"
"""


def tm(*args, check=True):
    out = sp.run(
        ["tmux", "-L", "varanda", "-f", "/dev/null", *args],
        env=env, cwd=root, text=True, capture_output=True, timeout=5,
    )
    if check and out.returncode:
        raise AssertionError((args, out.stderr))
    return out.stdout.strip()


def wait(condition, what):
    for _ in range(150):
        if condition():
            return
        time.sleep(0.04)
    raise AssertionError("Timeout: " + what)


def varanda(*args, answers=()):
    (root / "answers").write_text("".join(a + "\n" for a in answers))
    for old in root.glob("dialog.*"):
        old.unlink()
    sp.run([binary, *args], env=env, cwd=root, check=True, timeout=10)
    assert (root / "answers").read_text() == "", "unused answers"


def last_dialog():
    files = sorted(root.glob("dialog.*"), key=lambda f: int(f.suffix[1:]))
    return files[-1].read_text().splitlines()


def main_panes():
    return tm("list-panes", "-t", "=Desk:", "-F", "#{pane_id}").split()


def labels(target="=Desk:"):
    return tm("list-panes", "-t", target, "-F", "#{@label}").split()


def hidden():
    rows = tm("list-panes", "-s", "-t", "=Desk", "-F", "#{@varanda_hidden} #{@label}")
    return sorted(l.split()[1] for l in rows.splitlines() if l.startswith("1 "))


def layout():
    return tm("display-message", "-p", "-t", "=Desk:", "#{window_layout}")


def status():
    right = tm("display-message", "-p", "-t", "=Desk:", "#{E:status-right}")
    assert "minimized" not in right, right
    return tm("display-message", "-p", "-t", "=Desk:", "#{E:window-status-current-format}")


def saved():
    return (root / ".config/varanda/workspaces/Desk.workspace").read_text().splitlines()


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
    if os.environ.get("VARANDA_TEST_TMUX"):
        (root / "tmux").symlink_to(Path(os.environ["VARANDA_TEST_TMUX"]).resolve(strict=True))
    (root / "zenity").write_text(ZENITY)
    (root / "zenity").chmod(0o700)
    sp.run([binary, "--init"], env=env, check=True, capture_output=True)
    try:
        a = tm("new-session", "-d", "-s", "Desk", "-x", "160", "-y", "42", "-P", "-F", "#{pane_id}", "-c", tmp)
        b = tm("split-window", "-h", "-t", a, "-P", "-F", "#{pane_id}", "-c", tmp)
        c = tm("split-window", "-v", "-t", b, "-P", "-F", "#{pane_id}", "-c", tmp)
        for i, (pane, label) in enumerate([(a, "Server"), (b, "Logs"), (c, "Tests")]):
            tm("set-option", "-pt", pane, "@uid", f"id{i}")
            tm("set-option", "-pt", pane, "@label", label)
        tm("resize-pane", "-t", a, "-x", "50")
        # A newer session must never receive Desk's hidden terminals: outside
        # tmux, break-pane without a destination picks the latest session.
        tm("new-session", "-d", "-s", "Other", "-c", tmp)
        sp.run([binary, "--reload"], env=env, cwd=root, check=True)
        # Test the actual menu with both layout encodings on newer tmux.
        for modern in ("off", "on"):
            tm("set-option", "-gq", "new-layouts", modern)
            if modern == "on" and not tm("show-options", "-gqv", "new-layouts"):
                continue
            for count in (2, 3, 4, 5):
                target = tm("new-session", "-d", "-s", "Grid", "-x", "160", "-y", "42", "-P", "-F", "#{pane_id}")
                for _ in range(count - 1):
                    tm("split-window", "-d", "-t", target)
                    tm("select-layout", "-t", target, "tiled")
                before = tm("list-panes", "-t", target, "-F", "#{pane_id}").split()
                for i, pane in enumerate(before):
                    tm("set-option", "-pt", pane, "@uid", f"grid{i}")
                    tm("set-option", "-pt", pane, "@label", f"Grid{i}")
                if modern == "on":
                    assert tm("display-message", "-p", "-t", target, "#{window_layout}").startswith("{")
                varanda("menu", target, answers=["Arrange in a grid by columns"])
                rows = tm("list-panes", "-t", target, "-F", "#{pane_id} #{pane_left} #{pane_top}")
                positions = {pane: (int(x), int(y)) for pane, x, y in
                             (row.split() for row in rows.splitlines())}
                expected = [before] if count == 2 else [before[::2], before[1::2]]
                columns = sorted({xy[0] for xy in positions.values()})
                assert [[p for p in sorted(positions, key=positions.get) if positions[p][0] == x]
                        for x in columns] == expected, (count, modern, positions, before)
                tm("kill-window", "-t", target)
        tm("set-option", "-gq", "new-layouts", "off")
        print("Column grids keep 2–5 panes in tiled reading order.")
        full, order = layout(), main_panes()
        pid = tm("display-message", "-p", "-t", b, "#{pane_pid}")

        # Menu + lists Minimize under Terminal; no Restore item yet.
        varanda("menu", a, answers=["CANCEL"])
        items = last_dialog()
        assert "Minimize terminal" in items and not any(i.startswith("Restore minimized") for i in items), items
        assert "minimized" not in status()

        varanda("menu", b, answers=["Minimize terminal"])
        assert main_panes() == [a, c] and hidden() == ["Logs"]
        assert tm("display-message", "-p", "-t", "=Other:", "#{session_windows}") == "1"
        assert tm("display-message", "-p", "-t", b, "#{pane_pid}") == pid, "process kept"
        assert "3 panes" in status() and status().index("3 panes") < status().index("▾ 1 minimized"), status()
        assert any(r.startswith("id1\tLogs\t0\t") and r.endswith("\tmin") for r in saved()), saved()
        assert sum(1 for r in saved()[1:] if r.count("\t") == 4) == 2
        print("Minimize keeps the process, marks the toolbar and saves the terminal.")

        # tmux keys can reach the hidden window: the hook switches back.
        tm("next-window", "-t", "=Desk")
        wait(lambda: tm("display-message", "-p", "-t", "=Desk:", "#{@varanda_hidden}") == "", "switch back")
        assert main_panes() == [a, c]
        # A window made with tmux's own keys is neither minimized nor saved.
        extra = tm("new-window", "-d", "-t", "=Desk:", "-P", "-F", "#{window_id}")
        assert "3 panes" in status() and status().index("3 panes") < status().index("▾ 1 minimized"), status()
        varanda("autosave", a)
        assert sum(1 for r in saved()[1:] if r.count("\t") == 4) == 2, saved()
        tm("kill-window", "-t", extra)
        print("Hidden windows stay hidden; other windows are not counted.")

        # Without the reloaded toolbar hook, Minimize is not offered.
        tm("set-hook", "-gu", "session-window-changed")
        varanda("menu", a, answers=["CANCEL"])
        assert "Minimize terminal" not in last_dialog()
        sp.run([binary, "--reload"], env=env, cwd=root, check=True)
        print("Minimize requires the reloaded toolbar.")

        varanda("menu", c, answers=["Minimize terminal"])
        assert main_panes() == [a] and hidden() == ["Logs", "Tests"]
        assert "3 panes" in status() and "▾ 2 minimized" in status(), status()
        varanda("menu", a, answers=["CANCEL"])
        items = last_dialog()
        assert "Minimize terminal" not in items and "Restore minimized (2)…" in items, items
        workspace = items[items.index("Workspace"):items.index("Terminal")]
        assert "Restore minimized (2)…" in workspace, workspace
        print("The last terminal on screen cannot be minimized.")

        # One at a time from the toolbar button, then all of them.
        varanda("restore", a, answers=[c])
        dialog = last_dialog()
        assert dialog[dialog.index("--cancel-label=Back") + 1:] == ["all", "All terminals", b, "Logs", c, "Tests"], dialog
        assert sorted(main_panes()) == sorted([a, c]) and hidden() == ["Logs"]
        varanda("menu", a, answers=["Restore minimized (1)…", "all"])
        assert main_panes() == order and layout() == full, (main_panes(), layout(), full)
        assert hidden() == [] and "minimized" not in status()
        assert tm("show-options", "-qv", "-t", "=Desk:", "@varanda_layout") == ""
        assert not any(r.endswith("\tmin") for r in saved())
        print("Restore brings back one or all terminals and the original layout.")

        # Close terminal on the last one on screen returns the others first.
        varanda("menu", b, answers=["Minimize terminal"])
        varanda("menu", c, answers=["Minimize terminal"])
        varanda("menu", a, answers=["Close terminal", ""])
        assert any("Minimized terminals return" in line for line in last_dialog()), last_dialog()
        assert sorted(labels()) == ["Logs", "Tests"] and hidden() == []
        print("Closing the last visible terminal restores the minimized ones.")

        # End the workspace with a minimized terminal and reopen it.
        varanda("menu", c, answers=["Minimize terminal"])
        varanda("menu", b, answers=["End workspace", ""])
        assert tm("has-session", "-t", "=Desk", check=False) == ""
        assert sp.run(["tmux", "-L", "varanda", "-f", "/dev/null", "has-session", "-t", "=Desk"],
                      env=env, capture_output=True).returncode != 0
        for old in root.glob("dialog.*"):
            old.unlink()
        (root / "answers").write_text("Desk\nCANCEL\n")
        m, s = pty.openpty()
        picker = sp.Popen([binary], env=env, cwd=root, stdin=s, stdout=s, stderr=s)
        os.close(s)
        wait(lambda: tm("list-clients", check=False) != "", "picker attach")
        picker_list = (root / "dialog.0").read_text()
        assert "Tests (bash, minimized)" in picker_list, picker_list
        assert labels() == ["Logs"] and hidden() == ["Tests"], (labels(), hidden())
        assert tm("display-message", "-p", "-t", "=Other:", "#{session_windows}") == "1"
        assert "▾ 1 minimized" in status()
        tm("detach-client", "-s", "=Desk")
        while picker.poll() is None:
            if select.select([m], [], [], 0.05)[0]:
                try:
                    os.read(m, 65536)
                except OSError:
                    break
        assert picker.wait(timeout=5) == 0
        os.close(m)
        print("A reopened workspace keeps its minimized terminal.")

        # The last shell on screen exits: the minimized one takes its place.
        logs = main_panes()[0]
        tm("send-keys", "-t", logs, "exit", "Enter")
        wait(lambda: tm("list-windows", "-t", "=Desk", "-F", "#{@varanda_hidden}") == "", "unhide hook")
        assert labels() == ["Tests"] and hidden() == []
        assert "minimized" not in status()
        print("When the last visible shell exits, the minimized terminal appears.")

        # Reopening puts every terminal back in its own place, not just the
        # same shape: with three or more, the order used to be reversed.
        def places():
            return tm("list-panes", "-t", "=Order:", "-F",
                      "#{@label} #{pane_left},#{pane_top} #{pane_width}x#{pane_height} #{pane_active}")

        for modern in ("off", "on"):
            tm("set-option", "-gq", "new-layouts", modern)
            one = tm("new-session", "-d", "-s", "Order", "-x", "160", "-y", "42", "-P", "-F", "#{pane_id}", "-c", tmp)
            two = tm("split-window", "-v", "-t", one, "-P", "-F", "#{pane_id}", "-c", tmp)
            three = tm("split-window", "-h", "-t", one, "-P", "-F", "#{pane_id}", "-c", tmp)
            four = tm("split-window", "-h", "-l", "30", "-t", two, "-P", "-F", "#{pane_id}", "-c", tmp)
            for i, pane in enumerate((one, two, three, four)):
                tm("set-option", "-pt", pane, "@uid", f"order{i}")
                tm("set-option", "-pt", pane, "@label", f"Order{i}")
            tm("select-pane", "-t", three)
            varanda("autosave", one)
            before = places()
            tm("kill-session", "-t", "=Order")
            (root / "answers").write_text("Order\nCANCEL\n")
            m, s = pty.openpty()
            termios.tcsetwinsize(s, (43, 160))  # One row for the toolbar.
            picker = sp.Popen([binary], env=env, cwd=root, stdin=s, stdout=s, stderr=s)
            os.close(s)
            wait(lambda: tm("list-clients", check=False) != "", "picker attach")
            assert places() == before, (modern, before, places())
            tm("kill-session", "-t", "=Order")
            while picker.poll() is None:
                if select.select([m], [], [], 0.05)[0]:
                    try:
                        os.read(m, 65536)
                    except OSError:
                        break
            picker.wait(timeout=5)
            os.close(m)
        print("A reopened workspace keeps each terminal in its place.")
    finally:
        sp.run(["tmux", "-L", "varanda", "-f", "/dev/null", "kill-server"], env=env, capture_output=True)
