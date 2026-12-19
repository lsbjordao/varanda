"""Exercise the real GTK window against a private Xvfb and tmux. Never type Enter."""
import ctypes as ct
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess as sp
import sys
import tempfile
import time
import zlib

binary = str(Path(sys.argv[1]).resolve(strict=True))
xvfb = shutil.which("Xvfb")
assert xvfb, "Xvfb is required for a private clipboard"
x = ct.CDLL("libX11.so.6")
xt = ct.CDLL("libXtst.so.6")
x.XOpenDisplay.restype = ct.c_void_p


def png(color):
    def block(name, body):
        return (struct.pack(">I", len(body)) + name + body +
                struct.pack(">I", zlib.crc32(name + body)))
    pixels = (b"\0" + bytes(color) * 96) * 96
    return (b"\x89PNG\r\n\x1a\n" +
            block(b"IHDR", struct.pack(">IIBBBBB", 96, 96, 8, 2, 0, 0, 0)) +
            block(b"IDAT", zlib.compress(pixels)) + block(b"IEND", b""))


def wait(test):
    for _ in range(150):
        result = test()
        if result:
            return result
        time.sleep(.05)
    raise AssertionError(f"Timeout at {test.__code__.co_firstlineno}")


def tm(*args):
    return sp.check_output(["tmux", "-L", "varanda", "-f", "/dev/null", *args],
                           cwd=root, env=env, text=True, timeout=5).strip()


def gui(title="Varanda · Attachments .*?"):
    tree = sp.check_output(["xwininfo", "-root", "-tree"], env=env, text=True)
    match = re.search(rf'(0x[0-9a-f]+) "{title}.*? (\d+)x(\d+)\+(\d+)\+(\d+)', tree)
    if match:
        wid, w, h, left, top = (int(v, 0) for v in match.groups())
        x.XSetInputFocus(display, wid, 2, 0)
        x.XFlush(display)
        return w, h, left, top


def key(*names):
    codes = [x.XKeysymToKeycode(display, x.XStringToKeysym(name.encode())) for name in names]
    for code in codes:
        xt.XTestFakeKeyEvent(display, code, 1, 0)
    for code in reversed(codes):
        xt.XTestFakeKeyEvent(display, code, 0, 0)
    x.XFlush(display)
    time.sleep(.25)


def click_send():
    w, h, left, top = gui()
    xt.XTestFakeMotionEvent(display, 0, left + w - 100, top + h - 38, 0)
    for press in [1, 0]:
        xt.XTestFakeButtonEvent(display, 1, press, 0)
    x.XFlush(display)
    time.sleep(.6)


def confirm():
    w, h, left, top = wait(lambda: gui("Confirm path paste"))
    xt.XTestFakeMotionEvent(display, 0, left + w - 60, top + h - 20, 0)
    for press in [1, 0]:
        xt.XTestFakeButtonEvent(display, 1, press, 0)
    x.XFlush(display)
    time.sleep(.5)


def launch(pane):
    proc = sp.Popen([binary, "attachments", "open", pane], env=env, cwd=root)
    processes.append(proc)
    wait(gui)
    time.sleep(.35)
    return proc


def clip(data=None):
    args = ["xclip", "-selection", "clipboard", "-t", "image/png"]
    if data is None:
        return sp.check_output([*args, "-o"], env=env)
    sp.run([*args, "-i"], input=data, env=env, check=True)


def state(name):
    return json.loads((cache / name / "tray.json").read_text())


def toolbar():
    import pty
    import termios
    master, slave = pty.openpty()
    termios.tcsetwinsize(slave, (40, 120))
    for opt in ("@uid", "@label"):
        tm("set-option", "-pt", "base", opt, "Base")
    for legacy in ("F8", "C-S-a"):
        tm("bind-key", "-n", legacy, "run-shell", "-b", '"$VARANDA_BIN" attachments open #{pane_id}')
    sp.run([binary, "--reload"], env=env, cwd=root, check=True)
    for line in tm("list-keys", "-T", "root").splitlines():
        if "attachments open" in line:
            assert "MouseDown1Status " in line
    assert "attachments open" in tm("list-keys", "-T", "prefix", "a")
    client = sp.Popen(["tmux", "-L", "varanda", "-f", "/dev/null", "attach", "-t", "base"],
                      env=env, cwd=root, stdin=slave, stdout=slave, stderr=slave)
    processes.append(client)
    try:
        wait(lambda: tm("list-clients"))
        time.sleep(.2)
        # Keep the shortcut hint in the F12 menu only.
        bar = tm("show-options", "-gv", "status-right")
        assert "Attach" in bar and "Ctrl+B" not in bar
        for sequence in (b"\033[<0;104;1M\033[<0;104;1m", b"\x02a"):
            os.write(master, sequence)
            wait(gui)
            time.sleep(.25)
            key("Escape")
            wait(lambda: not gui())
        print("Toolbar click, shortcut migration and Ctrl+B a passed")
    finally:
        tm("detach-client", "-s", "base")
        os.close(master)
        os.close(slave)
        client.wait(timeout=3)


def test(app):
    args = ["bash", "--norc", "-i"]
    if app == "python":
        args = ["/usr/bin/python3", "-q", "-i"]
    elif app == "codex":
        args = ["codex", "--no-daemon"]
    elif app == "claude":
        args = ["claude", "--strict-mcp-config", "--setting-sources", ""]
    if app in ("codex", "claude"):
        # Give the agent a separate foreground process group under interactive Bash,
        # as in a regular Varanda pane. No commands are typed into a shell.
        args = ["bash", "--norc", "-ic", '"$@"; exit', "launch", *args]
    pane = tm("new-session", "-d", "-s", app, "-x", "170", "-y", "44", "-P", "-F", "#{pane_id}", *args)
    for opt in ("@uid", "@label"):
        tm("set-option", "-pt", pane, opt, app)
    screen = lambda: tm("capture-pane", "-pt", pane)
    marker = {"codex": "›", "claude": "❯", "bash": "$", "python": ">>>"}[app]
    wait(lambda: marker in screen())
    time.sleep(.5)
    tm("send-keys", "-t", pane, "-l", "draft text ")
    wait(lambda: "draft text" in screen())
    proc = launch(pane)
    for i in range(2):
        data = png([20 + i, 60, 240])
        clip(data)
        key("Control_L", "v")
        wait(lambda: len(list((cache / app).glob("capture-*.png"))) == i + 1)
        fn = state(app)["pending"][i]["Managed"]["name"]
        assert (cache / app / fn).read_bytes() == data
    key("Escape")
    assert proc.wait(timeout=3) == 0 and clip() == data
    assert len(state(app)["pending"]) == 2
    proc = launch(pane)
    assert tm("display-message", "-pt", pane, "#{@varanda_attachments}") == "2"
    if app == "bash":
        # Changes after opening must not even paste paths into the old prompt.
        tm("select-pane", "-d", "-t", pane)
        click_send()
        confirm()
        assert "capture-" not in screen()
        tm("select-pane", "-e", "-t", pane)
        assert len(state(app)["pending"]) == 2
        tm("kill-pane", "-t", pane)
        click_send()
        confirm()
        key("Escape")
        assert len(state(app)["pending"]) == 2
        assert proc.wait(timeout=4) == 0
        # Restored terminal identity, fresh shell. Existing items are still pending.
        pane = tm("new-session", "-d", "-s", app, "-x", "170", "-y", "44", "-P", "-F", "#{pane_id}", *args)
        for opt in ("@uid", "@label"):
            tm("set-option", "-pt", pane, opt, app)
        wait(lambda: marker in screen())
        tm("send-keys", "-t", pane, "-l", "draft text ")
        proc = launch(pane)
    if app in ("bash", "python"):
        click_send()
        confirm()
        wait(lambda: screen().replace("\n","").count("capture-") == 2)
        assert "draft text" in screen() and not state(app)["pending"]
    else:
        click_send()
        try:
            wait(lambda: "[Image #2]" in screen())
        except AssertionError:
            print(state(app), screen()[-700:])
            raise
        assert "draft text" in screen() and not state(app)["pending"]
        assert not tm("list-buffers")
        assert clip() == data
    assert proc.wait(timeout=4) == 0
    if app in ("codex","claude"):
        # Seed originals directly so these checks are independent of the desktop picker.
        originals = [root / name for name in ["café 新 foto.png", "d'água.png", 'a"b.png'] +
                     [f"image-{i}.png" for i in range(7)]]
        for i, path in enumerate(originals):
            path.write_bytes(png([77, i, 101]))
        manifest = cache / app / "tray.json"
        tray = state(app)
        tray["pending"] = [{"Original": str(path)} for path in originals]
        manifest.write_text(json.dumps(tray))
        proc = launch(pane)
        click_send()
        wait(lambda: "[Image #12]" in screen().replace("\n", "").replace("  ", ""))
        for i in range(1, 13):
            assert f"[Image #{i}]" in screen().replace("\n", "").replace("  ", "")
        assert proc.wait(timeout=4) == 0 and not state(app)["pending"]
        assert all(path.read_bytes() == png([77,i,101]) for i,path in enumerate(originals))
        assert not tm("list-buffers")
        # Switch to the single-event list and verify the two references.
        paths = [root / "first.txt", root / "second.txt"]
        for path in paths:
            path.write_text("local file")
        tray = state(app)
        tray["pending"] = [{"Original": str(path)} for path in paths]
        manifest.write_text(json.dumps(tray))
        proc = launch(pane)
        w, h, left, top = gui()
        xt.XTestFakeMotionEvent(display, 0, left + 75, top + h - 38, 0)
        x.XFlush(display)
        time.sleep(.15)
        xt.XTestFakeButtonEvent(display, 5, 1, 0)
        xt.XTestFakeButtonEvent(display, 5, 0, 0)
        x.XFlush(display)
        time.sleep(.2)
        click_send()
        assert proc.wait(timeout=4) == 0
        wait(lambda: "second.txt" in screen())
        assert "first.txt" in screen() and "draft text" in screen()
        assert not tm("list-buffers") and clip() == data
    print(app, "passed")


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    cache = root / ".cache/varanda/attachments"
    env = dict(PATH=os.environ["PATH"], HOME=tmp, XDG_RUNTIME_DIR=tmp, TMUX_TMPDIR=tmp,
               LANG="C.UTF-8", TERM="xterm-256color", SHELL="/bin/bash", GDK_BACKEND="x11",
               NO_AT_BRIDGE="1", GSETTINGS_BACKEND="memory", CODEX_HOME=tmp + "/.codex",
               OPENAI_BASE_URL="http://127.0.0.1:1", CLAUDE_CONFIG_DIR=tmp + "/.claude",
               ANTHROPIC_AUTH_TOKEN="offline", ANTHROPIC_BASE_URL="http://127.0.0.1:1",
               CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
    server = sp.Popen([xvfb, "-displayfd", "1", "-nolisten", "tcp", "-screen", "0",
                       "1280x800x24"], stdout=sp.PIPE, stderr=sp.DEVNULL, env=env)
    processes = []
    try:
        number = server.stdout.readline().decode().strip()
        assert number.isnumeric()
        env["DISPLAY"] = ":" + number
        display = ct.c_void_p(x.XOpenDisplay(env["DISPLAY"].encode()))
        assert display
        tm("new-session", "-d", "-s", "base", "sleep", "120")
        toolbar()
        test("bash")
        env["VARANDA_ATTACHMENT_PROGRAM"] = os.path.realpath("/usr/bin/python3")
        test("python")
        del env["VARANDA_ATTACHMENT_PROGRAM"]
        if "--agents" in sys.argv:
            (root / ".codex").mkdir()
            (root / ".codex/auth.json").write_text('{"OPENAI_API_KEY":"sk-offline-test"}')
            (root / ".codex/config.toml").write_text(f'[projects."{tmp}"]\ntrust_level = "trusted"\n')
            (root / ".claude").mkdir()
            (root / ".claude/.claude.json").write_text(json.dumps({
                "hasCompletedOnboarding": True, "projects": {tmp: {"hasTrustDialogAccepted": True}}}))
            test("codex")
            test("claude")
    finally:
        for process in processes:
            if process.poll() is None:
                process.terminate()
                process.wait()
        if (root / f"tmux-{os.getuid()}" / "varanda").is_socket():
            tm("kill-server")
        server.terminate()
        server.wait()
