#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp" PATH="$tmp/bin:$PATH" TMUX_PANE=%4
root="$HOME/.config/varanda"
mkdir -p "$root/history" "$tmp/bin"
cp src/clear.bash "$root/"
export HISTFILE="$root/history/one.history"
printf 'echo previous\n' > "$HISTFILE"
printf 'echo other\n' > "$root/history/two.history"
cat > "$tmp/bin/tmux" <<'MOCK'
#!/bin/bash
[[ "$1 $2 $3 $4 $5 $6" == '-L varanda-v2 display-message -p -t %4' ]] || exit 1
printf 'one %s Server\n' "$TEST_PID"
MOCK
chmod +x "$tmp/bin/tmux"
# Requires Python 3 and pexpect.
python3 - <<'PYTEST'
import pexpect
shell = pexpect.spawn("bash", ["--noprofile", "--rcfile", "src/terminal.bash", "-i"], encoding="utf8", timeout=5)
shell.setecho(False)
shell.sendline("PS1='READY> '; export TEST_PID=$BASHPID")
shell.expect_exact("READY> ")
def run(line):
    shell.sendline(line)
    shell.expect_exact("READY> ")
run("echo before")
for choice, result, path in [("n", "Cancelled.", "cancel"), ("y", "Command history cleared for Server.", "after")]:
    shell.sendline("varanda clear")
    shell.expect_exact("[y/N] ")
    shell.sendline(choice)
    shell.expect_exact(result)
    shell.expect_exact("READY> ")
    run('history > "$HOME/' + path + '"')
run("echo fresh")
shell.sendline('HISTFILE="$HOME/.config/varanda/history/two.history" varanda clear')
shell.expect_exact("Nothing cleared.")
shell.sendline("exit")
shell.expect(pexpect.EOF)
PYTEST
grep -q 'echo previous' "$tmp/cancel"
grep -q 'echo before' "$tmp/cancel"
if grep -Eq 'echo (before|previous)|varanda clear$' "$tmp/after"; then exit 1; fi
if grep -Eq 'echo (before|previous)' "$HISTFILE"; then exit 1; fi
grep -q 'echo fresh' "$HISTFILE"
test "$(cat "$root/history/two.history")" = 'echo other'
echo 'History confirmation, in-memory cleanup, persistence and isolation passed.'
