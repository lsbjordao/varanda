"""Exercise the unmodified binary with real PTYs and doubles for tmux, agents and clipboard."""

import argparse
import contextlib
import fcntl
import json
import os
import shutil
import pty
import re
import select
import stat
import statistics
import struct
import subprocess as sp
import tempfile
import termios
import time
import unicodedata
from pathlib import Path

FIX = Path(__file__).resolve().parent / "fixtures"
MD = (FIX / "response.md").read_text()
BASH = MD.split("```bash\n")[1].split("```")[0]
TMUX = r"""#!/bin/bash
set -eu
while [[ $1 = -* ]]; do
    case $1 in -N) shift;; -L) test "$2" = varanda; shift 2;; -f) shift 2;; *) exit 5;; esac
done
case $1 in
display-message)
    if [[ $5 == '#{session_name}' ]]; then echo Desk; exit; fi
    if [[ $5 == '#{@varanda_reader}' ]]; then cat "$HOME/$4.mode" 2>/dev/null || echo; exit; fi
    printf '%s\t%s\t%s\tuid\tICC\t%s/varanda\n' "$ROOT" "$4" "$ROOT" "$HOME";;
list-clients) printf '%s %s\n%s /dev/pts/999\n' "$ROOT" "$CLIENT" "$PPID";;
set-option) echo "${!#}" > "$HOME/$4.mode";;
list-panes) for f in "$HOME"/*.mode; do echo "$(basename "$f" .mode) $(cat "$f")"; done;;
display-popup)
    test "$3" = -c && test "$4" = "$CLIENT"
    test "$5" = -t && test "$6" = "$TMUX_PANE"
    while [[ $1 != -- ]]; do shift; done
    shift
    echo $$ > "$HOME/viewer.pid"
    exec "$@" < "$CLIENT" > "$CLIENT" 2>&1;;
source-file) cat > "$HOME/bar";;
set-environment) :;;
*) exit 5;;
esac
"""
AGENT = r"""#!/usr/bin/python3
import os,sys,time,json,select,subprocess as sp
provider=os.path.basename(sys.argv[0])
open(os.path.join(os.environ["HOME"],provider+".argv"),"w").write(" ".join(sys.argv[1:]))
tty=int(os.environ["AGENT_TTY"])
for line in sys.stdin:
    start=time.monotonic_ns()
    p=sp.run([os.environ["VARANDA_BIN"],"snippets","ingest",provider],input=json.loads(line).encode(),capture_output=True,timeout=3)
    assert (p.returncode,p.stdout,p.stderr)==(0,b"",b""),(p.returncode,p.stdout,p.stderr)
    assert not select.select([tty],[],[],0)[0], "unexpected key"
    print((time.monotonic_ns()-start)/1e6,flush=True)
"""
CLIP = r"""#!/bin/bash
set -eu
if [[ $0 = */xclip ]]; then test "$*" = "-selection clipboard"; else test "$#" = 0; fi
if [[ -f "$HOME/fail" ]]; then exit 1; fi
# A helper outside its own session dies when tmux closes the popup.
if [[ "$(ps -o sid= -p $$ | tr -d ' ')" != "$$" ]]; then touch "$HOME/attached"; fi
cat > "$HOME/copied"
"""


def wait_for(fd, word):
    data = b""
    end = time.monotonic() + 4
    while time.monotonic() < end:
        if select.select([fd], [], [], 0.05)[0]:
            data += os.read(fd, 65536)
            if word.encode() in data and not select.select([fd], [], [], 0.002)[0]:
                return data
    raise AssertionError((word, data[-1200:]))


def plain(data, w=120):
    # Decode only Varanda's absolute cursor moves, screen clears and SGR.
    grid = [[" "] * w for _ in range(80)]
    x = y = 0
    for token in re.split(r"(\033\[[?0-9;]*[a-zA-Z])", data.decode()):
        if token == "\033[2J":
            grid = [[" "] * w for _ in range(80)]
        elif token.startswith("\033[") and token.endswith("H"):
            y, x = [int(s) - 1 for s in token[2:-1].split(";")]
        elif not token.startswith("\033"):
            for c in token:
                if x < w:
                    grid[y][x] = c
                x += 2 if unicodedata.east_asian_width(c) in "WF" else 1
    return "\n".join("".join(row).rstrip() for row in grid).strip("\n")


def size(fd, w, h):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", h, w, 0, 0))


class Agent:
    def __init__(self, stack, i, provider="codex", mode="reader"):
        self.env = dict(env, TMUX_PANE=f"%{i}")
        master, tty = pty.openpty()
        stack.callback(os.close, master)
        stack.callback(os.close, tty)
        self.master = master
        self.tty = tty
        size(tty, 60, 25)
        os.write(master, b"unsubmitted draft")
        self.proc = sp.Popen(
            [binary, mode, "launch", provider],
            env=dict(self.env, AGENT_TTY=str(tty)),
            stdin=sp.PIPE,
            stdout=sp.PIPE,
            pass_fds=(tty,),
            text=True,
        )
        stack.callback(self.stop)
        self.start, self.prompt, self.final = json.loads(
            (FIX / (provider + ".json")).read_text()
        )
        self.turn = 0
        self.send(self.start)

    def stop(self):
        if self.proc.stdin.closed:
            return
        self.proc.stdin.close()
        self.proc.wait(timeout=3)

    def send(self, event):
        s = event if isinstance(event, str) else json.dumps(event)
        self.proc.stdin.write(json.dumps(s) + "\n")
        self.proc.stdin.flush()
        return float(self.proc.stdout.readline())

    def post(self, text):
        self.turn += 1
        if "turn_id" in self.prompt:
            self.prompt["turn_id"] = self.final["turn_id"] = str(self.turn)
        self.send(self.prompt)
        return self.send(dict(self.final, last_assistant_message=text))

    def path(self):
        return next(
            (root / "varanda-reader").glob(
                f"*-{self.env['TMUX_PANE'][1:]}-{os.getpid()}-*.json"
            )
        )

    def status(self):
        return sp.check_output([binary, "reader", "status"], env=self.env, text=True)


class Popup:
    def __init__(self, agent, w, mode, extra):
        self.w = w
        self.master, self.tty = pty.openpty()
        self.before = termios.tcgetattr(self.tty)
        size(self.tty, w, 36)
        self.env = dict(agent.env, CLIENT=os.ttyname(self.tty), **extra)
        cmd = [mode, "open"] if mode != "menu" else ["menu"]
        start = time.monotonic_ns()
        self.proc = sp.Popen(
            [binary, *cmd, self.env["TMUX_PANE"], str(os.getpid())], env=self.env
        )
        self.frame = wait_for(self.master, "Esc")
        self.ms = (time.monotonic_ns() - start) / 1e6

    def key(self, key, expect="Esc"):
        os.write(self.master, key)
        self.frame = wait_for(self.master, expect)
        return plain(self.frame, self.w)

    def click(self, text, n=0, expect="Esc"):
        lines = plain(self.frame, self.w).splitlines()
        y = [
            i
            for i, line in enumerate(lines)
            if text in line and (text != " Copy" or "╭─" in line)
        ][n]
        x = lines[y].index(text)
        return self.key(f"\033[<0;{x + 1};{y + 1}M".encode(), expect)

    def close(self):
        os.write(self.master, b"\033")
        assert self.proc.wait(timeout=4) == 0
        assert termios.tcgetattr(self.tty) == self.before
        os.close(self.master)
        os.close(self.tty)


@contextlib.contextmanager
def popup(agent, w=80, mode="reader", **extra):
    ui = Popup(agent, w, mode, extra)
    try:
        yield ui
    finally:
        ui.close()


def conversation(stack):
    # Fenced text in a question must never turn into a copyable answer.
    first = "[Guia](https://example.org/um)\n~~~bash\necho um\n~~~"
    last = "[Guia](https://example.org/tres)\n~~~bash\necho tres\n~~~"
    for i, (provider, mode) in enumerate(
        [("codex", "reader"), ("claude", "reader"), ("codex", "snippets")], 4
    ):
        agent = Agent(stack, i, provider, mode)
        for prompt, reply in [
            ("Primeira pergunta\n~~~\npergunta oculta\n~~~", first),
            ("Segunda pergunta", "Resposta sem código"),
            ("Terceira pergunta", last),
        ]:
            agent.prompt["prompt"] = prompt
            agent.post(reply)
        if mode == "reader":
            with popup(agent) as u:
                screen = plain(u.frame)
                assert (
                    screen.index("Primeira pergunta")
                    < screen.index("Segunda pergunta")
                    < screen.index("Terceira pergunta")
                ), screen
                assert "Resposta sem código" in screen and "3/3" in screen
                u.key(b"m", "Copied")
                assert clip.read_text() == last
                assert "2/3" in u.key(b"\033[A")
                assert "3/3" in u.key(b"\033[B")
                assert "2/3" in u.key(b"[")
                assert "1/3" in u.click("‹")
                u.key(b"m", "Copied")
                assert clip.read_text() == first
                u.click("Copy URL", -1, "Copied")
                assert clip.read_text() == "https://example.org/tres"
                assert "1/3" in u.key(b"\033[H")
                assert "2/3" in u.key(b"]")
                assert "3/3" in u.key(b"\033[F")
                assert "2/3" in u.key(b"\033[5~")
                assert "3/3" in u.key(b"\033[6~")
                raw = u.click("Raw")
                assert "[Guia](https://example.org/um)" in raw and "~~~bash" in raw
        else:
            stored = agent.path().read_text()
            assert all(s not in stored for s in ("pergunta", "Guia", "Resposta"))
        with popup(agent, mode="snippets") as u:
            listed = plain(u.frame)
            assert (
                listed.index("── Turn 1 ─")
                < listed.index("echo um")
                < listed.index("── Turn 2 ─")
                < listed.index("No code blocks")
                < listed.index("── Turn 3 ─")
                < listed.index("echo tres")
            ), listed
            assert "pergunta" not in listed
            assert listed.count("╭─ 1") == 2
            if args.snapshots and i == 4:
                with Path(args.snapshots).open("a") as f:
                    f.write(f"\n## Snippets across turns\n\n~~~~text\n{listed}\n~~~~\n")
            u.click(" Copy", 0, "Copied")
            assert clip.read_bytes() == b"echo um\n"
            u.click(" Copy", -1, "Copied")
            assert clip.read_bytes() == b"echo tres\n"
            u.key(b"\033[H")
            u.key(b"c", "Copied")
            assert clip.read_bytes() == b"echo um\n"
        # A pending turn keeps earlier messages, including after compaction.
        if provider == "codex":
            agent.prompt["turn_id"] = agent.final["turn_id"] = "four"
        agent.send(dict(agent.prompt, prompt="Aguardando"))
        agent.send(dict(agent.start, source="compact"))
        with popup(agent, w=40, mode=mode) as u:
            assert "Response pending" in plain(u.frame, 40)
            assert "echo tres" in u.key(b"[")
            agent.send(dict(agent.final, last_assistant_message="~~~\nquatro\n~~~"))
            assert "New response available" in u.key(b"c")
            assert clip.read_bytes() == b"echo tres\n"
            assert "quatro" in u.key(b"r")
            agent.send(dict(agent.start, source="clear"))
            u.key(b"c", "session changed")
            assert "tres" not in agent.path().read_text()
        agent.stop()
        assert "Agent ended" in agent.status()


def check(stack):
    a = Agent(stack, 1)
    b = Agent(stack, 2, "codex", "snippets")
    c = Agent(stack, 3, "claude")
    a.prompt["prompt"] = "O que mudou e como você validou?"
    a.post(MD)
    long = "\t$ echo $(touch NEVER) #{foo} " + 300 * "x" + "  \n\n"
    b.post("secret prose\n~~~\nA\n~~~\n~~~~bash\n" + long + "~~~~\n~~~\nC\n~~~")
    c.post("~~~\nClaude\n~~~")
    assert "secret prose" not in b.path().read_text()
    assert "discard me" not in b.path().read_text()
    assert "O que mudou" in a.path().read_text()
    assert stat.S_IMODE(a.path().stat().st_mode) == 0o600
    assert stat.S_IMODE(a.path().parent.stat().st_mode) == 0o700
    assert "Reader" in a.status() and "Snippets" in b.status()
    # Codex must run hooks in this pane, not in its shared server.
    assert (root / "codex.argv").read_text() == "--no-daemon"
    assert (root / "claude.argv").read_text() == ""
    for w in [40, 80, 120]:
        with popup(a, w) as u:
            rendered = plain(u.frame, w)
            assert (
                "Correções realizadas" in rendered
                and "###" not in rendered
                and "#123" in rendered
            ), rendered
            assert "C#" in rendered and "Validação" in rendered and "Zero" in rendered
            u.key(b"\033[F")
            assert (
                "Copied" in u.click(" Copy", -1, expect="Copied")
                and clip.read_text() == BASH
            )
            snippets = u.key(b"\t")
            assert "2/2" in snippets and "bash" in snippets
            u.key(b"c", "Copied")
            assert clip.read_text() == BASH
            raw = u.click("Raw")
            assert "### Validação" in raw
            u.click("Copy Markdown", expect="Copied")
            assert clip.read_bytes() == MD.encode()
            u.key(b"\033[Z")
            u.click("Rendered")
            u.key(b"m", "Copied")
            assert clip.read_bytes() == MD.encode()
            if w == 80 and args.snapshots:
                Path(args.snapshots).write_text(
                    "# Reader PTY snapshots\n\n80 × 36, ANSI styles omitted.\n"
                    + "".join(
                        f"\n## {name}\n\n~~~~text\n{data}\n~~~~\n"
                        for name, data in [
                            ("Rendered", rendered),
                            ("Snippets", snippets),
                            ("Raw", raw),
                        ]
                    )
                )
    conversation(stack)
    # The menu offers only what the pane's opted-in run can show.
    # A Reader choice from an unmarked or Snippets pane opens nothing.
    for pane, expected in [(b.env["TMUX_PANE"], ["Snippets (F9)"]), ("%9", [])]:
        sp.run([binary, "menu", pane, str(os.getpid())], env=env, check=True, timeout=4)
        items = (root / "menu").read_text().splitlines()
        assert [i for i in items if i.startswith(("Reader", "Snippets"))] == expected, items
    # All lists every block in one scroll and keeps per-block Copy.
    with popup(b, 80, "snippets") as u:
        assert "All" in plain(u.frame) and "╭─ 3" not in plain(u.frame)
        listed = u.key(b"a")
        assert "╭─ 1" in listed and "╭─ 2" in listed
        assert "1  text" not in listed
        u.key(b"\033[C")
        u.key(b"\033[C")
        assert "╭─ 3" in u.key(b"c", "Copied")
        assert clip.read_text() == "C\n"
        assert not (root / "attached").exists()
        assert "1  text" in u.click("All")
    with popup(b, 40, "snippets", WAYLAND_DISPLAY="fake") as u:
        assert "2  bash" in u.key(b"\033[C")
        u.key(b"\r", "Copied")
        assert clip.read_bytes() == long.encode() and not (root / "NEVER").exists()
        (root / "fail").touch()
        assert "Copy failed" in u.key(b"c")
        (root / "fail").unlink()
    with popup(c, 80, "menu") as u:
        assert "Claude" in plain(u.frame)
        items = (root / "menu").read_text().splitlines()
        assert "Reader (F9)" in items and "Snippets" in items
        u.key(b"c", "Copied")
        assert clip.read_text() == "Claude\n"
        c.post("next")
        assert "New response available" in u.key(b"m")
        assert clip.read_text() == "~~~\nClaude\n~~~"
        assert "next" in u.key(b"r")
        assert "No code blocks" in u.key(b"\t")
    with popup(a, 80) as u, popup(c, 80) as other:
        assert "next" in plain(other.frame)
        assert "Correções" in plain(u.frame)
        u.click("Copy URL", expect="Copied")
        assert clip.read_text() == "https://example.org/guia#validacao"
        # A click on the link text opens it, detached from the popup.
        u.click("Documentação", expect="Opened")
        for _ in range(100):
            if (root / "opened").exists():
                break
            time.sleep(0.02)
        assert (root / "opened").read_text() == "https://example.org/guia#validacao"
        assert not (root / "attached").exists()
        u.w = 40
        size(u.tty, 40, 36)
        u.key(b"\033[F")
        u.click(" Copy", -1, expect="Copied")
        assert clip.read_text() == BASH
    with popup(a, 80, DISPLAY="") as u:
        assert "No clipboard" in u.key(b"m")
    # XWayland: without wl-copy, fall back to xclip. A PATH of only the
    # doubles and the tools they use hides any wl-copy installed on the host.
    (root / "wl-copy").rename(root / "wl-copy.off")
    tools = root / "tools"
    tools.mkdir()
    for tool in ["ps", "tr", "cat", "timeout", "basename"]:
        (tools / tool).symlink_to(shutil.which(tool))
    only = f"{root}:{tools}"
    clip.unlink()
    with popup(a, 80, WAYLAND_DISPLAY="fake", PATH=only) as u:
        u.key(b"m", "Copied")
        assert clip.exists()
    with popup(a, 80, WAYLAND_DISPLAY="fake", DISPLAY="", PATH=only) as u:
        assert "Install wl-copy or xclip" in u.key(b"m")
    (root / "wl-copy.off").rename(root / "wl-copy")
    a.post("~~~\n\x1b]52;c;abc\x07\0\n~~~\n[no](javascript:alert)")
    with popup(a) as u:
        assert "Only HTTP" in u.key(b"y")
        assert b"\x1b]52" not in u.frame
        assert "blocked" in u.key(b"c")
        assert "blocked" in u.key(b"m")
    a.post("A\r\n~~~sql\r\nSELECT 1;\r\n~~~\r\n")
    with popup(a, 80, NO_COLOR="1") as u:
        u.key(b"m", "Copied")
        assert clip.read_bytes() == b"A\r\n~~~sql\r\nSELECT 1;\r\n~~~\r\n"
        u.key(b"c", "Copied")
        assert clip.read_bytes() == b"SELECT 1;\n"
    # Exceeding only the extraction budget must keep the complete source.
    too_many = "~~~\nx\n~~~\n" * 65
    a.post(too_many)
    with popup(a, 40) as u:
        assert "Code or nesting limit" in plain(u.frame, 40)
        u.key(b"m", "Copied")
        assert clip.read_bytes() == too_many.encode()
        assert "Code or nesting limit" in u.click("Snippets")
    a.post("\n" * 20001 + "last line")
    with popup(a, 40) as u:
        assert "Formatting limit" in plain(u.frame, 40)
        assert "last line" in u.key(b"\033[F")
    a.post("~~~\nA\n~~~")
    with popup(a, 26) as u:
        assert "Resize" in plain(u.frame, 26)
        u.w = 80
        size(u.tty, 80, 36)
        assert "Rendered" in u.key(b" ")
    a.post("line\n" * 80 + MD)
    with popup(a) as u:
        u.key(b"\033[F")
        u.click(" Copy", -1, expect="Copied")
        assert clip.read_text() == BASH
        path = a.path()
        state = json.loads(path.read_text())
        state["received"] -= 1801
        path.write_text(json.dumps(state))
        u.key(b"m", "Expired")
        assert clip.read_text() == BASH
        assert "O que mudou" not in path.read_text() and "Corre" not in path.read_text()
    a.post(MD)
    path = a.path()
    path.unlink()
    outside = root / "outside"
    outside.write_text("unchanged")
    path.symlink_to(outside)
    a.send(a.prompt)
    assert "Unsafe" in a.status() and outside.read_text() == "unchanged"
    path.unlink()
    old = a
    a = Agent(stack, 1)
    a.post(MD)
    before = a.path().read_bytes()
    old.post("late")
    assert a.path().read_bytes() == before
    a.send("{")
    assert "Invalid hook" in a.status()
    a.post(MD)
    a.send("x" * (4 * 1024 * 1024 + 1))
    assert "4 MiB" in a.status()
    a.post("x" * (2 * 1024 * 1024 + 1))
    assert "2 MiB" in a.status()
    a.post(MD)
    with popup(a) as u:
        a.send(dict(a.start, source="resume"))
        u.key(b"c", "session changed")
    a.post(MD)
    with popup(a) as u:
        sp.run([binary, "reader", "blocks"], env=env, check=True)
        u.key(b"m", "session changed")
    assert "Corre" not in a.path().read_text() and "discard me" not in a.path().read_text()
    a.post(MD)
    assert "Corre" not in a.path().read_text()
    with popup(a) as u:
        sp.run([binary, "reader", "off"], env=env, check=True)
        u.key(b"c", "revoked")
    assert not list((root / "varanda-reader").glob("*.json"))
    a.send(a.start)
    for ag in [a, b, c]:
        assert termios.tcgetwinsize(ag.tty) == (25, 60)
        os.write(ag.master, b"\n")
        assert os.read(ag.tty, 4096) == b"unsubmitted draft\n"
    # Hooks after revocation stay neutral. Exercise a fresh generation separately.
    assert not list((root / "varanda-reader").glob("*.json"))
    d = Agent(stack, 3)
    d.post(MD)
    d.stop()
    assert "Agent ended" in d.status()
    (root / "varanda-reader").rmdir()
    (root / "varanda-reader").symlink_to(root / "other")
    result = sp.run(
        [binary, "reader", "launch", "codex"],
        env=a.env,
        timeout=3,
        check=False,
        capture_output=True,
    )
    assert result.returncode and not (root / "other").exists()
    print("PTY, fixtures, copy, identity, limits, permissions and revocation passed")


def bench(stack, mode):
    print(mode)
    a = Agent(stack, 1, mode=mode)
    for n in (1, 20):
        durations = []
        opens = []
        memory = []
        for _ in range(30):
            md = "~~~python\nprint(1)\n~~~\n" * n
            durations.append(a.post(md.ljust(65536)))
            a.post(md)
            with popup(a, mode=mode) as u:
                opens.append(u.ms)
                proc = Path("/proc") / (root / "viewer.pid").read_text().strip()
                assert int(proc.name) == u.proc.pid
                assert proc.joinpath("exe").resolve() == binary
                memory.append(
                    int(
                        re.search(
                            r"VmRSS:\s+(\d+)", proc.joinpath("status").read_text()
                        )[1]
                    )
                )
        for label, samples in [
            ("ingest ms", durations),
            ("popup ms", opens),
            ("viewer KiB", memory),
        ]:
            print(
                n, label, len(samples), statistics.median(samples), sorted(samples)[28]
            )


parser = argparse.ArgumentParser()
parser.add_argument("binary", type=Path)
parser.add_argument("--bench", action="store_true")
parser.add_argument("--snapshots")
args = parser.parse_args()
binary = args.binary.resolve()
if args.snapshots:
    args.snapshots = Path(args.snapshots).resolve()
with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as stack:
    root = Path(temp)
    stack.enter_context(contextlib.chdir(root))
    env = {
        "HOME": temp,
        "XDG_RUNTIME_DIR": temp,
        "TMUX_TMPDIR": temp,
        "TMUX": f"{temp}/varanda,{os.getpid()},0",
        "ROOT": str(os.getpid()),
        "VARANDA_BIN": str(binary),
        "TERM": "xterm-256color",
        "LANG": "C.UTF-8",
        "DISPLAY": ":fake",
        "PATH": temp + ":/usr/bin:/bin",
    }
    os.mknod(root / "varanda", stat.S_IFSOCK | 0o600)
    for name, code in {
        "tmux": TMUX,
        "codex": AGENT,
        "claude": AGENT,
        "xclip": CLIP,
        "wl-copy": CLIP,
        "xdg-open": '#!/bin/sh\n[ "$(ps -o sid= -p $$ | tr -d " ")" = "$$" ] || touch "$HOME/attached"\nprintf "%s" "$1" > "$HOME/opened"\n',
        "zenity": '#!/bin/sh\nprintf "%s\\n" "$@" > "$HOME/menu"\necho "Reader (F9)"\n',
    }.items():
        (root / name).write_text(code)
        (root / name).chmod(0o700)
    clip = root / "copied"
    for _ in range(2):
        sp.run([binary, "--reload"], env=env, check=True)
        assert (root / "bar").read_bytes() == (
            FIX.parents[1] / "src/bar.conf"
        ).read_bytes()
    assert not (root / "varanda-reader").exists()
    orphan = sp.run(
        [binary, "snippets", "ingest", "codex"],
        input=b"{}",
        check=False,
        capture_output=True,
        env=env,
    )
    assert orphan.returncode == 0 and not orphan.stdout and not orphan.stderr
    assert not (root / "varanda-reader").exists()
    if args.bench:
        bench(stack, "reader")
        bench(stack, "snippets")
    else:
        check(stack)
