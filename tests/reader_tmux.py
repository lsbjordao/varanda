"""Native tmux 3.4 smoke test. No personal server, settings, agents or clipboard."""

import contextlib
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
fixture = (Path(__file__).parent / "fixtures/response.md").read_text()
agent = r"""#!/usr/bin/python3
import json, os, select, subprocess, sys, time, tty
from pathlib import Path
pane=os.environ["TMUX_PANE"]
provider=Path(sys.argv[0]).name
tty.setraw(0)
for event in ["SessionStart","UserPromptSubmit","Stop"]:
    data={"session_id":pane[1:]+"-session","hook_event_name":event,"turn_id":"T",
          "source":"startup","last_assistant_message":pane+" Agent\n"+Path("response").read_text()}
    subprocess.run([os.environ["BIN"],"snippets","ingest",provider],
                   input=json.dumps(data).encode(),check=True)
print("draft",flush=True)
Path(pane+".ready").touch()
while True:
    if select.select([0],[],[],.1)[0]:
        with open(pane+".keys","ab") as f:
            f.write(os.read(0,1024))
    print(".",end="",flush=True)
    Path(pane+".tick").touch()
"""


def tm(*args):
    return sp.check_output(
        ["tmux", "-L", "varanda", "-f", "/dev/null", *args],
        env=env,
        cwd=root,
        text=True,
        timeout=5,
    ).strip()


def wait(condition):
    for _ in range(120):
        if condition():
            return
        time.sleep(0.04)
    raise AssertionError("Timeout in isolated tmux test")


def attach():
    m, s = pty.openpty()
    stack.callback(os.close, m)
    stack.callback(os.close, s)
    termios.tcsetwinsize(s, (42, 120))
    p = sp.Popen(
        ["tmux", "-L", "varanda", "-f", "/dev/null", "attach", "-t", "Desk"],
        cwd=root,
        env=env,
        stdin=s,
        stdout=s,
        stderr=s,
    )
    clients.append((p, m))
    return m


def read(fd):
    data = b""
    deadline = time.monotonic() + 0.25
    while time.monotonic() < deadline and select.select([fd], [], [], 0.04)[0]:
        data += os.read(fd, 65536)
    return data


def click(fd, x):
    os.write(fd, f"\033[<0;{x};1M\033[<0;{x};1m".encode())


def popup(fd, other, pane):
    before = tm("display-message", "-p", "-t", pane, "#{pane_width}x#{pane_height}")
    read(fd)
    read(other)
    click(fd, 116)  # Menu +; the zenity double chooses Reader (F9).
    data = bytearray()

    def appeared():
        data.extend(read(fd))
        return b"Rendered" in data

    wait(appeared)
    assert b"Rendered" not in read(other)
    assert (
        tm("display-message", "-p", "-t", pane, "#{pane_width}x#{pane_height}")
        == before
    )
    tick = root / (pane + ".tick")
    then = tick.stat().st_mtime_ns
    wait(lambda: tick.stat().st_mtime_ns > then)
    (root / "copy").unlink(missing_ok=True)
    os.write(fd, b"m")
    wait(lambda: (root / "copy").exists() and (root / "copy").stat().st_size > 0)
    assert (root / "copy").read_text() == pane + " Agent\n" + fixture
    os.write(fd, b"\033")
    time.sleep(0.25)
    assert not list(root.glob("*.keys"))


with tempfile.TemporaryDirectory() as tmp, contextlib.ExitStack() as stack:
    root = Path(tmp)
    clients = []
    env = {
        "HOME": tmp,
        "XDG_RUNTIME_DIR": tmp,
        "TMUX_TMPDIR": tmp,
        "PATH": tmp + ":/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "TERM": "xterm-256color",
        "DISPLAY": ":fake",
        "BIN": binary,
        "SHELL": "/bin/bash",
    }
    (root / "response").write_text(fixture)
    for name, source in {
        "codex": agent,
        "claude": agent,
        "xclip": '#!/bin/sh\ncat > "$HOME/copy"\n',
        # Records the list. With a cancel file it closes like Back.
        "zenity": "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$HOME/menu\"\n"
        "[ -e \"$HOME/cancel\" ] && exit 1\necho 'Reader (F9)'\n",
    }.items():
        (root / name).write_text(source)
        (root / name).chmod(0o700)
    try:
        ids = []
        for i, provider in enumerate(["codex", "codex", "claude"]):
            create = (
                ["new-session", "-s", "Desk", "-x", "120", "-y", "42"]
                if i == 0
                else ["split-window", "-v"]
            )
            pane = tm(
                *create,
                "-d",
                "-P",
                "-F",
                "#{pane_id}",
                "-c",
                tmp,
                'while [ ! -e start ]; do sleep .02; done; exec "$BIN" reader launch '
                + provider,
            )
            ids.append(pane)
            for k, v in [("@uid", f"test{i}"), ("@label", f"Panel{i}")]:
                tm("set-option", "-pt", pane, k, v)
        for _ in range(2):
            sp.run([binary, "--reload"], cwd=root, env=env, check=True)
        assert tm("show-options", "-gv", "set-titles-string") == "Varanda · tmux"
        (root / "start").touch()
        wait(lambda: len(list(root.glob("*.ready"))) == 3)
        a, b = attach(), attach()
        wait(lambda: len(tm("list-clients").splitlines()) == 2)
        for pane in ids:
            tm("select-pane", "-t", pane)
            time.sleep(0.25)
            popup(a, b, pane)
        tm("swap-pane", "-s", ids[0], "-t", ids[1])
        tm("set-option", "-pt", ids[0], "@label", "Renamed")
        tm("select-pane", "-t", ids[0])
        tm("detach-client", "-s", "Desk")
        a, b = attach(), attach()
        wait(lambda: len(tm("list-clients").splitlines()) == 2)
        time.sleep(0.25)
        popup(b, a, ids[0])
        assert not list(root.glob("*.keys"))
        # `reader launch` execs the agent, so its mark outlives it. Back at
        # the pane's own Bash prompt, Menu + drops the stale mark and offers
        # a new launch instead of Reader.
        shell = tm("split-window", "-d", "-P", "-F", "#{pane_id}", "-c", tmp)
        for k, v in [("@uid", "test9"), ("@label", "Shell"), ("@varanda_reader", "Reader")]:
            tm("set-option", "-pt", shell, k, v)
        wait(lambda: tm("display-message", "-p", "-t", shell, "#{pane_current_command}") == "bash")
        (root / "cancel").touch()
        sp.run([binary, "menu", shell], cwd=root, env=env, check=True, timeout=5)
        items = (root / "menu").read_text().splitlines()
        assert "Start Codex with Reader" in items and "Start Claude with Reader" in items, items
        assert not any(i.startswith(("Reader", "Snippets")) for i in items), items
        # Three sections, with only the Action column printed on a choice.
        rows = items[items.index("--cancel-label=Back") + 1 :]
        assert "--print-column=2" in items and "--hide-header" in items, items
        assert rows[:2] == ["Workspace", "Arrange side by side"], rows
        terminal = rows.index("Terminal")
        assert rows[terminal + 1] == "New terminal on the right", rows
        assert [r for r in rows[::2] if r] == ["Workspace", "Terminal", "Project"], rows
        assert rows[-4:] == [
            "Project",
            "Explorer (Ctrl+B then Shift+E)",
            "",
            "Access Git (Ctrl+B then Shift+G)",
        ], rows
        assert rows[terminal - 1] == "End workspace" and len(rows) % 2 == 0, rows
        assert tm("display-message", "-p", "-t", shell, "#{@varanda_reader}") == ""
        # A running launched agent keeps its Reader entries.
        sp.run([binary, "menu", ids[0]], cwd=root, env=env, check=True, timeout=5)
        items = (root / "menu").read_text().splitlines()
        assert "Reader (F9)" in items and "Start Codex with Reader" not in items, items
        (root / "cancel").unlink()
        print(
            "Native toolbar, two clients, three panes, swap, rename, reconnect, input isolation and stale Reader marks passed."
        )
    finally:
        if (root / f"tmux-{os.getuid()}" / "varanda").is_socket():
            tm("kill-server")
        for client, master in clients:
            # A detached client can still be flushing a full PTY of redraws.
            deadline = time.monotonic() + 3
            while client.poll() is None and time.monotonic() < deadline:
                read(master)
            client.wait(timeout=3)
