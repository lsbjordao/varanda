# Reader implementation and verification

## Scope of the evidence

Reader and Snippets share a document model and preserve the saved workspace format. The CLI probes below used isolated settings. The native tmux tests used simulated agents.

| Layer | Evidence on this machine | Remaining checks |
| --- | --- | --- |
| Codex CLI 0.179.0 | The real noninteractive CLI ran the launcher and the ingest executable. SessionStart bound a session. UserPromptSubmit supplied a turn ID and moved the state to pending. The CLI marked both hooks as failed after timeouts in an earlier diagnostic probe, despite delivery of both payloads. | Successful completion of a real interactive turn, Stop, resume, subagents and normal persisted hook trust |
| Claude Code 2.1.353 | The real print-mode CLI invoked SessionStart and UserPromptSubmit. Both inherited the test context. Standard input was empty, including on a second probe. The adapter reported invalid input and retained no reply. | A working JSON pipe and real final Stop, plus interactive resume and subagents |
| tmux 3.4 | The native test passed with two attached clients and three panes. It checked opening Reader from **Menu +**, popup isolation, background output, swap, rename, detach and reconnect. | Interactive runs with live agents and the desktop terminal emulator |
| GTK desktop | Isolated Broadway display with a browser client and private session bus. Checked loss of focus, Esc, Markdown copy, switching to Snippets in the same window, resizing by dragging a corner, closing with × and restoring the resized dimensions. | Native desktop compositor behavior on Wayland and X11 |
| Terminal and clipboard | Real Linux PTYs running the release binary at 40, 80 and 120 columns. The [snapshots](reader-snapshots.md) decode actual terminal output. Clipboard doubles checked stdin bytes and X11 arguments. | Desktop Wayland, X11 and Zenity, actual emulator appearance and clipboard ownership |

The integration suite uses Codex and Claude doubles in the same directory. No paid calls, user credentials, personal configuration changes or live server operations were needed.

CLI probes used temporary HOME, CLI configuration and runtime directories, a minimal environment, dummy local endpoints at 127.0.0.1 port 1 and synthetic prompts. Codex hook trust was bypassed only for the reviewed disposable hooks in this isolated probe. A second pass used the actual launch and ingest commands with a tmux double and a one-second provider hook timeout. The Codex state advanced from waiting to bound to pending. The Claude state advanced twice to the invalid-input diagnostic. These tests establish environment inheritance, with a simulated tmux identity. Neither produced a model response. The offline diagnostic run was closed after the client started retrying the unavailable local endpoint.

## Contracts and tradeoffs

- [Codex hooks](https://developers.openai.com/codex/hooks/) supply session identity and a turn ID for prompt and Stop. The adapter requires an exact match. A missing or null final message invalidates the response. User hooks require review. The unsupported fork source is rejected.
- [Claude Code hooks](https://code.claude.com/docs/en/hooks) distinguish Stop from SubagentStop. The common prompt and Stop contract does not guarantee a shared turn ID. The adapter accepts one Stop per pending prompt in the same run and session and checks a turn ID when supplied on prompt. This relies on synchronous ordered delivery. A delayed, untagged Stop delivered after a later prompt in that session is indistinguishable. Do not use asynchronous handlers. Both adapters reject subagent fields and unknown events. A fresh session, resume or clear invalidates an open snapshot. Compaction within the same session preserves the conversation and any pending prompt.
- The launcher replaces itself with the CLI. Binding checks the Varanda socket owner and inode, live server and pane process start times, pane ID and Varanda metadata, random launch generation, provider, process ancestry and session. A new process cannot claim a prior run simply by using the same directory. The **Menu +** and F9 bindings capture pane and client PID, resolves the attached tty and rechecks identities after a menu dialog. The menu lock is released before opening Reader. The graphical viewer uses a GTK application per live pane. Its size preference uses the stable terminal ID. When GTK cannot connect to a display, the tmux popup remains available. The [tmux 3.4 popup implementation](https://github.com/tmux/tmux/blob/3.4/cmd-display-menu.c) accepts separate argv entries. The [tmux manual](https://man.openbsd.org/tmux) describes user ranges on Status and the right-hand range on StatusRight.
- Temporary files are written atomically under a short directory lock. Reader saves prompts and final replies. Snippets-only runs keep block bodies and language names by turn. Both omit the original event envelope. The hook caps standard input at 4 MiB and 300 ms. tmux queries use a 400 ms timeout plus 100 ms kill grace. Hook errors return neutral success. The viewer revalidates the live pane, agent, permission, session and old snapshot age before copy. An updated answer in the same session stays behind Refresh. Clipboard writes have a two-second deadline.
- Reader accepts up to 2 MiB of Markdown per final reply. The 13 MiB runtime file limit applies to the serialized history, including escaped characters. The oldest whole turns are removed first. The viewer parses replies individually and caches layouts near the visible turns. Copy targets use the turn and the block or link within it. Snippets extracts on ingestion and retains only logical code bodies. Exceeding 64 blocks or 1 MiB aggregate code disables individual copy without truncation. Full mode keeps Raw and source copy within the Markdown limit.
- The offline Cargo cache contained Crossterm and Unicode width and grapheme libraries. A full Markdown crate with the needed fence behavior was unavailable offline. The focused Rust parser covers common fenced lists and quotes, ATX and Setext headings, simple emphasis and inline code, lists, tasks, simple links and pipe tables. It is a subset of Markdown. Complex nested inline syntax, escaped pipes, reference links and tab-indented list markers can display literally or differently. Raw is authoritative. Parsing limits include 64 container levels, 20,000 formatted lines, 16 table columns and bounded repeated headers. Excessive formatting falls back to Raw. HTML is never executed.
- GTK draws the desktop view with Pango. The terminal fallback uses Crossterm for input, resize, mouse and terminal restoration. Both share the document, hit targets and copy checks. The layout uses graphemes and terminal cell widths. A small line lexer covers Bash, Python, Rust, JavaScript, TypeScript, R, SQL and JSON. It limits highlighting to 2,000 lines per block, 2,048 bytes per line and 128 spans per line. Long or unknown syntax stays readable as plain text. No grammar bundle, Ratatui, extra interpreter or downloads at popup time. The dependency versions are recorded in `Cargo.lock`.

## Reproduction

From the checkout, use a recent Rust toolchain and Python 3.11+ with pexpect for the history test. The PTY test uses a private, unbound socket inode and a PATH-local tmux double. The native test creates its own HOME, XDG_RUNTIME_DIR and TMUX_TMPDIR, launches synthetic agents only, records any keys reaching them and cleans up only its private server.

```bash
cargo fmt --check
cargo test --locked
cargo build --locked
cargo clippy --locked --all-targets -- -D warnings
bash tests/menu.sh
bash tests/upgrade.sh
bash tests/history.sh
cargo build --locked --release
python3 tests/reader.py target/release/varanda --snapshots docs/reader-snapshots.md
python3 tests/reader.py target/release/varanda --bench
bash verify.sh
python3 tests/reader_tmux.py target/release/varanda
```

The PTY and native tmux tests use an unavailable display to exercise the terminal fallback. The history test requires pexpect.

The PTY suite checks prompt and reply ordering, per-turn separators, code-free replies, keyboard and mouse copy across turns, pending responses, compaction, the fixture in all views, scroll and resize hit targets, two simultaneous viewers, keyboard and mouse, source and block bytes, trailing whitespace, CRLF, a 300-character line, unchanged draft input, terminal restoration, both clipboard commands, connection failures, missing displays, OSC/NUL, shell syntax, symlinks, oversize and invalid events, Raw fallback for 65 blocks and 20,001 blank lines, replacement launches, process exit, expiry, session change, downgrade and revocation. It exercises simulated clients. The native script additionally targets streaming, two attached tmux clients and opening Reader from **Menu +** after swap, rename and reconnect.

## Performance

AMD Ryzen 9 9900X, 12 cores and 24 logical CPUs, Linux x86-64, rustc 1.100.1, Cargo release profile. These measurements predate conversation history, GTK attachments and the optional chime. No Reader daemon, closed-popup polling or additional resident Varanda process. The current graphical viewer runs in the click handler. The viewer runs only while open. A desktop clipboard owner may outlive a copy.

| Mode | Blocks | Ingest median / p95, ms | First frame median / p95, ms | Viewer RSS median / p95, KiB |
| --- | ---: | ---: | ---: | ---: |
| Reader | 1 | 1.59 / 1.71 | 7.78 / 8.35 | 2940 / 2964 |
| Reader | 20 | 1.42 / 1.71 | 7.39 / 8.31 | 2982 / 3012 |
| Snippets | 1 | 1.40 / 1.68 | 7.27 / 8.03 | 2936 / 2960 |
| Snippets | 20 | 1.40 / 1.49 | 7.19 / 8.16 | 2932 / 2964 |

Each row uses 30 warm runs. The p95 is sample 29 in sorted order. Ingest measures spawning the hook through exit for a Stop with 65,536 ASCII message bytes plus its envelope. First frame measures the open command through the rendered footer and a 2 ms PTY drain window for 1 or 20 short Python blocks at 80 × 36. RSS comes from the viewer’s /proc status after that frame and includes shared pages. These values exclude emulator and real tmux server costs. The simulated path meets the proposed 100 ms and 200 ms budgets. Native end-to-end latency and memory are still unknown.

For the remaining desktop check, follow [setup](reader.md) with a disposable workspace and reviewed hooks. During an already authorized normal turn, check that the most recent response appears, select the second block, copy it into a scratch editor, and click a different terminal. Type into it and check that the Reader stays open. Resize Reader by dragging a corner, close with **×**, reopen and verify the dimensions. Check the draft, switch clients and repeat after resume. Revoke access from another shell while the window is open and verify that copying becomes unavailable.
