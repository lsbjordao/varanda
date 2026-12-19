"""Exercise a disposable tmux server with simulated agent UIs and silent audio."""
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
import time

binary = str(Path(sys.argv[1]).resolve(strict=True))
with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp)
    env = dict(HOME=tmp, PATH=tmp + ":/usr/bin:/bin", TMUX_TMPDIR=tmp,
               LANG="C.UTF-8", TERM="xterm-256color", SHELL="/bin/bash")

    def tm(*args):
        return sp.check_output(["tmux", "-L", "varanda", "-f", "/dev/null", *args],
                               env=env, cwd=tmp, text=True, timeout=5).strip()

    def run(*args):
        return sp.check_output([binary, *args], env=env, cwd=tmp, text=True, timeout=5)

    def sounds():
        return len(list(home.glob("played.*")))

    def wait(condition):
        for _ in range(60):
            if condition():
                return
            time.sleep(.1)
        raise AssertionError(f"timeout at line {condition.__code__.co_firstlineno}")

    for name in ["paplay", "pw-play", "aplay"]:
        player = home / name
        player.write_text('#!/bin/bash\ncat > "played.$$"\n')
        player.chmod(0o700)
    run("chime", "test")
    assert sounds() == 1 and next(home.glob("played.*")).stat().st_size == 48000
    assert "off" in run("chime", "status")
    try:
        for name in ["codex", "claude", "shell"]:
            exe = "/bin/bash"
            if name != "shell":
                exe = str(home / name)
                shutil.copy("/bin/bash", exe)
            (home / name).with_suffix(".txt").write_text("• Anything?\n› ")
            pane = tm("new-session", "-d", "-s", name, "-x", "120", "-y", "36",
                      "-P", "-F", "#{pane_id}", exe, "-c",
                      r'''while :; do printf '\033[2J\033[H'; cat "$1.txt"; sleep .15; done''',
                      "test", name)
            tm("set-option", "-pt", pane, "@uid", name)
        run("chime", "on")
        run("--reload")
        run("--reload")
        time.sleep(1.8)
        assert sounds() == 1
        (home / "shell.txt").write_text("• ignored?\n› ")
        (home / "codex.txt").write_text("• Done.\n› draft?")
        time.sleep(1.5)
        assert sounds() == 1
        (home / "codex.txt").write_text("• Quer publicar?\n› draft")
        wait(lambda: sounds() == 2)
        time.sleep(1.4)
        assert sounds() == 2
        (home / "claude.txt").write_text("⏺ Confirmar?\n────\n❯ ")
        wait(lambda: sounds() == 3)
        (home / "codex.txt").write_text("Which?\nenter to submit answer · esc to interrupt")
        wait(lambda: sounds() == 4)
        # Replace one question with another without an intervening idle frame.
        (home / "codex.txt").write_text("Which file?\n› 1. A\n  2. B\nenter to submit answer")
        wait(lambda: sounds() == 5)
        (home / "codex.txt").write_text("Which file?\n  1. A\n› 2. B\nenter to submit answer")
        time.sleep(.9)
        assert sounds() == 5
        (home / "codex.txt").write_text("Working...")
        time.sleep(.8)
        # Both panes need a separate sound, including the same reopened dialog.
        (home / "codex.txt").write_text("Which file?\n› 1. A\n  2. B\nenter to submit answer")
        (home / "claude.txt").write_text("Do you want to proceed?\n❯ 1. Yes\n  2. No\nEsc to cancel · Tab to amend")
        wait(lambda: sounds() == 7)
        (home / "claude.txt").write_text("Another question?\n❯ 1. Yes\n  2. No\nEnter to select · Esc to cancel")
        wait(lambda: sounds() == 8)
        run("chime", "off")
        (home / "claude.txt").write_text("⏺ Another question?\n❯ ")
        time.sleep(1.5)
        assert sounds() == 8 and "off" in run("chime", "status")
        print("Chime, two detached agents, shell isolation, redraws, reload and mute passed.")
    finally:
        if (home / f"tmux-{os.getuid()}" / "varanda").is_socket():
            tm("kill-server")
