#!/bin/bash
# varanda extra-deps against stub programs on a private PATH and HOME.
set -eu
bin=$(realpath "${1:-target/debug/varanda}")
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/bin" "$tmp/home"
stub() { printf '#!/bin/sh\n%s\n' "${2:-exit 0}" > "$tmp/bin/$1"; chmod +x "$tmp/bin/$1"; }
run() { env -i HOME="$tmp/home" PATH="$tmp/bin" DISPLAY=:9 "$@" "$bin" extra-deps; }

# Only bash and apt-get: required tools missing, exit 1, apt command suggested.
ln -s "$(command -v bash)" "$tmp/bin/bash"
stub apt-get
if out=$(run 2>&1); then echo "expected failure"; exit 1; fi
grep -q 'MISSING  tmux' <<<"$out"
grep -q 'missing  Git TUI .*gitui, lazygit or tig' <<<"$out"
grep -q 'missing  terminal' <<<"$out"
grep -q 'sudo apt install tmux zenity coreutils pulseaudio-utils xclip xdg-utils' <<<"$out"
echo "Missing tools are reported with an apt command."

# tmux older than 3.4 is a failure even when present.
stub tmux 'echo "tmux 3.2a"'
stub zenity
if out=$(run 2>&1); then echo "expected failure"; exit 1; fi
grep -q 'found 3.2; upgrade tmux' <<<"$out"
grep -q 'sudo apt install tmux' <<<"$out"
! grep -q 'Nothing to install' <<<"$out" || exit 1
echo "An old tmux is rejected."

# Everything present, Claude hooks merged from the documented example.
stub tmux 'echo "tmux 3.4"'
for t in timeout aplay xclip xdg-open claude git gitui x-terminal-emulator; do stub "$t"; done
mkdir -p "$tmp/home/.claude"
cp "$(dirname "$0")/../docs/reader/claude.json" "$tmp/home/.claude/settings.json"
out=$(run)
grep -q 'Nothing to install.' <<<"$out"
grep -q 'missing  pane padding   needs tmux ≥ 3.6; found 3.4' <<<"$out"
grep -q 'ok       claude hooks' <<<"$out"
grep -q 'ok       gitui' <<<"$out"
grep -q 'ok       terminal .*x-terminal-emulator' <<<"$out"
grep -q 'skip     codex' <<<"$out"
stub tmux 'echo "tmux 3.8a"'
! grep -q 'pane padding' <<<"$(run)" || exit 1
stub tmux 'echo "tmux 3.4"'
echo "A complete setup passes."

# Any supported Git TUI is sufficient. List all installed choices.
rm "$tmp/bin/gitui"
stub lazygit
stub tig
out=$(run)
grep -q 'ok       lazygit' <<<"$out"
grep -q 'ok       tig ' <<<"$out"
grep -q 'Nothing to install.' <<<"$out"

# Optional gaps keep exit 0 but suggest packages; partial hooks are named.
rm "$tmp/bin/aplay" "$tmp/bin/xclip"
printf '{"hooks":{"Stop":[{"hooks":[{"command":"varanda snippets ingest claude"}]}]}}' \
  > "$tmp/home/.claude/settings.json"
out=$(run)
grep -q 'sudo apt install pulseaudio-utils xclip' <<<"$out"
grep -q 'lacks SessionStart, UserPromptSubmit' <<<"$out"
echo "Optional gaps do not fail and are explained."

# Codex: a commented handler in config.toml does not count; a live one does.
stub codex
printf '# command = "varanda snippets ingest codex"\n' > "$tmp/home/config.toml"
mkdir -p "$tmp/home/.codex" && mv "$tmp/home/config.toml" "$tmp/home/.codex/"
grep -q 'missing  codex hooks    no ~/.codex/hooks.json' <<<"$(run)"
printf 'command = "varanda snippets ingest codex"\n' > "$tmp/home/.codex/config.toml"
grep -q 'ok       codex hooks    found in ~/.codex/config.toml' <<<"$(run)"
echo '{bad' > "$tmp/home/.codex/hooks.json"
grep -q 'warn     codex hooks    ~/.codex/hooks.json is not valid JSON' <<<"$(run)"
echo "Codex hooks.json and config.toml are told apart."

# Without timeout the players cannot run and Reader cannot query panes.
rm "$tmp/bin/timeout"; stub aplay
out=$(run)
grep -q 'players start through timeout: the chime stays silent' <<<"$out"
grep -q 'Reader and Snippets cannot query panes' <<<"$out"
echo "A missing timeout is explained."

# No HOME: no panic, hooks skipped instead of read from the current folder.
out=$(cd "$tmp/home" && env -i PATH="$tmp/bin" DISPLAY=:9 "$bin" extra-deps)
grep -q 'currently unknown' <<<"$out"
grep -q 'skip     claude hooks   HOME and CLAUDE_CONFIG_DIR unset' <<<"$out"
echo "An unset HOME is handled."
