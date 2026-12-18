# Varanda

**Terminal workspaces for Linux, with mouse controls for tmux.**

Keep a server, tests and an interactive shell in one window. Name the panes, drag the dividers and switch projects without stopping your commands.

Working with Codex CLI or Claude Code? You can [attach screenshots](#attachments) to a draft, [hear a chime](#agent-question-chime) when an agent asks a question, or [read a reply and copy a code block](#optional-reader-and-snippets) without leaving the terminal.

![Example workspace showing the Server and Tests panes above a full-width Shell](docs/workspace.svg)

[Install](#install) · [First workspace](#your-first-workspace) · [Controls](#everyday-controls) · [Session behavior](#what-stays-open) · [Upgrade](#update-and-troubleshoot) · [Release notes](CHANGELOG.md)

Varanda runs in your terminal emulator. The Rust launcher uses Zenity for workspace and folder dialogs and GTK 3 for the attachment tray. tmux manages the panes and running processes. No AI agent is required to use Varanda.

> **Running** reconnects you to the same processes. **Saved** opens fresh Bash shells in the last saved layout. Reopening a workspace never replays old commands.

## Install

Use a Linux desktop with Bash, a UTF-8 terminal with mouse support, tmux 3.4 or later, Zenity, GTK 3.24 development files and a current stable Rust toolchain with Cargo. On Ubuntu or Pop!_OS, install the system dependencies and build from the repository.

```bash
sudo apt install git build-essential pkg-config libgtk-3-dev tmux zenity
git clone https://github.com/lsbjordao/varanda.git
cd varanda
cargo install --locked --path . --force
varanda --version
varanda
```

If Cargo is missing, install [Rust and Cargo](https://rustup.rs/) first. If your shell cannot find Varanda, check that Cargo’s bin directory (usually `~/.cargo/bin`) is on your PATH. Start Varanda directly from your terminal emulator, outside any existing terminal multiplexer.

### Optional desktop tools

| Feature | What you need |
| --- | --- |
| Agent question chime | One working audio player from `paplay`, `pw-play` or `aplay`. The command `varanda chime test` plays a sample without changing your preference. |
| Attachments | GTK reads clipboard images directly on Wayland and X11. No agent hooks are required. |
| Reader and Snippets | [Agent hooks and a launch command](docs/reader.md). Install `wl-clipboard` on Wayland or `xclip` on X11 to copy text. |

## Your first workspace

1. Choose **+ New workspace**, name it `Web`, select your project folder and name the first terminal `Server`.
2. Choose **Menu + → New terminal on the right**. Pick a folder and name it `Tests`. Start a command in either pane.
3. Click a pane to focus it. Use **✎** next to the active name to rename it, or **⇄ Swap** to exchange positions with another terminal. Drag a divider to resize.
4. Click **Workspaces** to leave the session running. Select `Web` again to reconnect.

Names accept up to 32 ASCII letters, digits, underscores and hyphens. A leading hyphen is reserved. Project directories may contain spaces. Avoid `#` and control characters in project paths.

## What stays open?

| Action | What happens |
| --- | --- |
| Workspaces | Detaches the view. Commands continue on the running tmux server. |
| Quit in the picker | Closes the launcher. Detached sessions keep running. |
| Menu + → Close terminal | Stops that pane, including its running process. Closing the last pane saves and ends the workspace. |
| Menu + → Rename workspace | Renames the running workspace and its saved layout. Histories are kept. |
| Rename workspace (picker) | Renames a running or saved workspace from the workspace list. |
| Menu + → End workspace | Saves the layout and ends all its terminals for every attached client. |
| Open a saved workspace | Starts fresh shells with the saved names, directories, layout and histories. Previous commands are never replayed. |
| Remove saved workspace | Removes a stopped workspace’s layout file. Its folders and history files remain. |

A reboot ends the live processes. Saved layouts survive. The last recorded foreground program is a label for reference. Use **Workspaces** after changing directories to save the latest paths before shutting down.

## Everyday controls

| To do this | Use |
| --- | --- |
| Open terminal actions | **Menu +** or **F12** |
| Add files and screenshots to the active pane | **📎 Attach**, **F8** or **Menu + → Attach** |
| Enable or mute the chime across workspaces | **Menu + → Sound for agent questions…** or **Mute agent questions** |
| Read an opted-in agent response | **F9**, **Reader** or **Menu + → Reader** |
| Copy a single code block | **Snippets** or **Menu + → Snippets**, choose a block, then **Copy** |
| Rename the active terminal | **✎** next to its name |
| Exchange two terminals | **⇄ Swap**, then select the other terminal |
| Resize a pane | Drag its divider |
| Reorganize existing terminals | **Arrange side by side**, **Stack vertically** or **Arrange in a grid** |
| Focus on a single terminal | **Maximize or restore** |

Varanda saves after layout changes, renames, swaps, divider releases and returns to the picker. An abrupt exit may lose recent changes. Mouse pointer feedback depends on tmux and your terminal.

## Agent question chime

Choose **Menu + → Sound for agent questions…** to hear a short two-note bell when Codex CLI or Claude Code asks a question or requests approval. The setting applies to all Varanda workspaces, including detached sessions. It works with agents that are already running.

| Command | Effect |
| --- | --- |
| `varanda chime test` | Play the sound once |
| `varanda chime on` | Enable alerts and remember the preference |
| `varanda chime status` | Show the saved preference |
| `varanda chime off` | Mute alerts, also available from **Menu + → Mute agent questions** |

**Off by default.** While enabled, one local monitor checks up to 20 visible lines near the cursor about once a second in recognized local agent panes. It looks for interactive questions, approval dialogs and replies ending in a question mark. It keeps process identifiers and duplicate detection state between checks. No screen text is saved or sent.

The monitor skips questions already visible at startup, ordinary shell panes and tmux copy mode. Simultaneous questions share a chime. Detection depends on the CLI layout and wording. Long replies, translations and brief prompts can be missed. An example question can also trigger an alert.

## Attachments

1. Focus the pane containing your draft. Choose **📎 Attach** or press **F8**. **Ctrl+Shift+A** also works when your terminal and tmux distinguish it from Ctrl+A.
2. Drop local files, choose **Add files…** or press **Ctrl+V** inside the window after each screenshot. Each paste keeps a separate full-resolution capture. Varanda leaves the system clipboard unchanged.
3. Review thumbnails and sizes, use the arrows to reorder items or **×** to remove one. Closing the window keeps the pending tray for that terminal.
4. Choose **Paste into terminal**. Check the image markers in Codex or Claude Code, finish your draft and submit it yourself. Other files are path references. Bash asks before inserting shell-quoted paths.

Original files stay in place. Varanda keeps clipboard captures in a private cache. The default seven-day retention applies to orphaned captures. Pending items and files needed by a live pane stay protected. Run `varanda attachments clean` to remove eligible orphans immediately.

See [Attachments setup, privacy and compatibility tests](docs/attachments.md) for supported prompts, retention and troubleshooting.

## Optional Reader and Snippets

Reader opens the latest final assistant response in a tmux popup. Use **Rendered** for formatted Markdown, **Snippets** for code blocks and **Raw** for the original Markdown. Press **Tab** to switch views and **Esc** to close. The popup leaves the agent prompt alone.

**Off by default.** Code and replies may contain secrets. Snippets keeps only fenced code. Reader keeps the full final response, including prose. Both use private runtime files with a 30-minute access limit. A clipboard manager may keep a copy longer. No background service is required.

Read [setup, permissions and rollback](docs/reader.md) before enabling hooks. After setup, choose one launch command for a new local session in a Varanda pane.

```bash
varanda snippets launch codex
varanda reader launch claude
```

Reader and Snippets appear in the toolbar and **Menu +** only in a pane running a launched agent. Both launch modes accept either CLI. Existing unwrapped sessions stay outside the integration. See the [three PTY snapshots](docs/reader-snapshots.md) and [validation report](docs/reader-validation.md) for current test coverage. End-to-end support for the installed CLIs remains experimental. Use the agent’s own `/copy` if a response is unavailable.

## Clear command history

To clear the commands you recall with the **Up Arrow** in the current terminal, run this at a Varanda Bash prompt.

```bash
varanda clear
```

Type **y** and press **Enter** to confirm, or press **Enter** alone to cancel.

Once confirmed, Varanda clears this terminal’s Bash history from memory and its saved history file. Other terminals keep their histories. Text already on screen and in scrollback stays visible. The standard `clear` command still works as usual. This is not a secure erasure tool.

New terminals load the command automatically. To enable it in a terminal you already have open, run the following once after updating.

```bash
varanda --reload
source ~/.config/varanda/clear.bash
```

## Local data and privacy

Varanda uses a separate tmux server named `varanda` and one tmux window per workspace. Create panes through Varanda so each gets a stable terminal ID, a separate history and its own attachment tray.

| Local path | Contents |
| --- | --- |
| `$XDG_CACHE_HOME/varanda/attachments/` | Private per-terminal trays and clipboard captures. Defaults to `~/.cache/varanda/attachments/` |
| `~/.config/varanda/chime` | Presence of this file enables the question chime |
| `$XDG_RUNTIME_DIR/varanda-reader/` | Opted-in agent responses or code blocks with a 30-minute access limit |
| `~/.config/varanda/workspaces/` | Layouts, terminal names, IDs, focus, last programs and paths |
| `~/.config/varanda/history/` | Plaintext Bash history per terminal |
| `~/.config/varanda/clear.bash` | Bash integration for `varanda clear` |
| `~/.config/varanda/terminal.bash` | Generated Bash startup script that loads your `~/.bashrc` |

Use the up arrow at a Bash prompt to recall commands. Inside an interactive program, the program handles the arrow keys. Bash history settings still apply. Keep secrets out of command lines and keep this folder private. Varanda creates directories with mode 700 and files with mode 600.

## Update and troubleshoot

**Upgrading from the `varanda-v2` socket?** This version uses `varanda`. Existing processes stay on the old server. Check them with `tmux -L varanda-v2 list-sessions` and reconnect with `tmux -L varanda-v2 attach-session -t Web`, replacing `Web` with your session name. Avoid opening a second copy of the same saved workspace while its old session is running. Reloading the toolbar does not move processes between servers.

Install the [build dependencies](#install), including `pkg-config` and `libgtk-3-dev`, before updating an older checkout. Then update the current branch and reinstall.

```bash
git pull --ff-only
cargo install --locked --path . --force
```

Run `varanda --reload` to refresh the toolbar if the `varanda` server is already running. Otherwise, start `varanda` normally. An already open launcher keeps its original code until you quit the picker and run `varanda` again. This is especially important when updating from a build that reported an installation path error.

- **Missing folder** — Restore the saved path before reopening the workspace. An interrupted restore can leave a partial session.
- **Launcher closed unexpectedly** — Run `tmux -L varanda list-sessions`. To reconnect directly to the example workspace, use `tmux -L varanda attach-session -t Web`.
- **Settings location** — Run `varanda --init` to initialize and print the directory. Use `varanda --help` for CLI options.

## Test

```bash
cargo test --locked
cargo build --locked
bash tests/upgrade.sh
bash tests/history.sh
bash tests/menu.sh
python3 tests/reader.py target/debug/varanda
bash verify.sh
python3 tests/reader_tmux.py target/debug/varanda
python3 tests/chime.py target/debug/varanda
python3 tests/attachments.py target/debug/varanda
```

The upgrade regression uses temporary command doubles. The history test requires Python 3 and pexpect. It runs Bash in a temporary terminal with a simulated tmux identity. The tmux tests create separate servers. The chime test uses simulated agents and silent audio players. The Attachments test uses Xvfb, xclip, xwininfo, libXtst and Python 3. See [the test matrix](docs/attachments.md#reproducing-the-tests) for Wayland and optional CLI checks. For a desktop smoke test, create a disposable workspace, split it, rename and swap panes, then drag the divider. Detach and reconnect. End the workspace and reopen it to check paths, layout and separate histories.
