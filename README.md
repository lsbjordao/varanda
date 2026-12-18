# Varanda

**Terminal workspaces for Linux, with mouse controls for tmux.**

Keep your server on the left, tests on the right and a shell below. Name the terminals, drag the dividers and switch projects without stopping your commands.

![Example workspace showing the Server and Tests panes above a full-width Shell](docs/workspace.svg)

**v0.1.0** · [Install](#install) · [First workspace](#your-first-workspace) · [Session behavior](#what-stays-open) · [Release notes](CHANGELOG.md)

Varanda runs inside your terminal emulator. A small Rust launcher opens Zenity dialogs for choosing workspaces and folders. tmux manages the panes and running processes. You can use the toolbar for everyday actions without memorizing tmux key bindings.

> **Running** reconnects you to the same processes. **Saved** opens fresh Bash shells in the last saved layout. Reopening a workspace never replays old commands.

## Install

Use a Linux desktop with Bash, a UTF-8 terminal with mouse support, tmux 3.4 or later, Zenity and a current stable Rust toolchain with Cargo. On Ubuntu or Pop!_OS, install the system dependencies and build from the repository.

```bash
sudo apt install git build-essential tmux zenity
git clone https://github.com/lsbjordao/varanda.git
cd varanda
cargo install --locked --path . --force
varanda --version
varanda
```

If Cargo is missing, install [Rust and Cargo](https://rustup.rs/) first. If your shell cannot find Varanda, check that Cargo’s bin directory (usually `~/.cargo/bin`) is on your PATH. Start Varanda directly from your terminal emulator, outside any existing terminal multiplexer.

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
| Rename the active terminal | **✎** next to its name |
| Exchange two terminals | **⇄ Swap**, then select the other terminal |
| Resize a pane | Drag its divider |
| Reorganize existing terminals | **Arrange side by side**, **Stack vertically** or **Arrange in a grid** |
| Focus on a single terminal | **Maximize or restore** |

Varanda saves after layout changes, renames, swaps, divider releases and returns to the picker. An abrupt exit may lose recent changes. Mouse pointer feedback depends on tmux and your terminal.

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

Varanda uses a separate tmux server named `varanda-v2` and one tmux window per workspace. The socket name is retained for compatibility. Create panes through Varanda so each gets an ID and a history file.

| Local path | Contents |
| --- | --- |
| `~/.config/varanda/workspaces/` | Layouts, terminal names, IDs, focus, last programs and paths |
| `~/.config/varanda/history/` | Plaintext Bash history per terminal |
| `~/.config/varanda/clear.bash` | Bash integration for `varanda clear` |
| `~/.config/varanda/terminal.bash` | Generated Bash startup script that loads your `~/.bashrc` |

Use the up arrow at a Bash prompt to recall commands. Inside an interactive program, the program handles the arrow keys. Bash history settings still apply. Keep secrets out of command lines and keep this folder private. Varanda creates directories with mode 700 and files with mode 600.

## Update and troubleshoot

From your checkout, update the current branch and reinstall.

```bash
git pull --ff-only
cargo install --locked --path . --force
varanda --reload
```

Use `--reload` only while a Varanda server is running. It refreshes the toolbar. An already open launcher keeps its original code until you quit the picker and run `varanda` again. This is especially important when updating from a build that reported an installation path error.

- **Missing folder** — Restore the saved path before reopening the workspace. An interrupted restore can leave a partial session.
- **Launcher closed unexpectedly** — Run `tmux -L varanda-v2 list-sessions`. To reconnect directly to the example workspace, use `tmux -L varanda-v2 attach-session -t Web`.
- **Settings location** — Run `varanda --init` to initialize and print the directory. Use `varanda --help` for CLI options.

## Test

```bash
cargo test --locked
cargo build --locked
bash tests/upgrade.sh
bash tests/history.sh
bash verify.sh
```

The upgrade regression uses temporary command doubles. The history test requires Python 3 and pexpect. It runs Bash in a temporary terminal with a simulated tmux identity. The final script creates a separate tmux test server. For a desktop smoke test, create a disposable workspace, split it, rename and swap panes, then drag the divider. Detach and reconnect. End the workspace and reopen it to check paths, layout and separate histories.
