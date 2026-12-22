# Varanda

**Terminal workspaces for Linux, with mouse controls for tmux.**

Keep a server, tests and an interactive shell in one window. Name the panes, drag the dividers and switch projects without stopping your commands.

Working with Codex CLI or Claude Code? You can [attach screenshots](#attachments) to a draft, [hear a chime](#agent-question-chime) when an agent asks a question, or [read a conversation and copy a code block](#optional-reader-and-snippets) without leaving the terminal.

![Varanda workspace with a server, a test run and a shell in three named panes under a clickable toolbar](docs/images/workspace.png)

[Visual tour](docs/tour.md) · [Install](#install) · [Dependencies](#dependencies) · [First workspace](#your-first-workspace) · [Controls](#everyday-controls) · [Session behavior](#what-stays-open) · [Upgrade](#update-and-troubleshoot) · [Release notes](CHANGELOG.md)

Varanda runs in your terminal emulator. The Rust launcher uses Zenity for workspace and folder dialogs and GTK 3 for the attachment tray. tmux manages the panes and running processes. No AI agent is required to use Varanda.

## What you can do

| | |
| --- | --- |
| **[Switch projects](#what-stays-open)**<br>Pick a workspace and return to the same running commands.<br>[![Workspace picker with running and saved workspaces](docs/images/picker.png)](docs/tour.md#pick-a-workspace) | **[Browse and edit files](#explorer)**<br>Read Markdown and JSON, edit and search in a separate window.<br>[![Explorer showing a rendered README](docs/images/explorer-markdown.png)](docs/tour.md#read-markdown) |
| **[Attach screenshots](#attachments)**<br>Collect files and captures, then paste them into an agent draft.<br>[![Attachments tray with two screenshots and a file](docs/images/attachments.png)](docs/tour.md#attach-files-and-screenshots) | **[Read agent replies](#optional-reader-and-snippets)**<br>Follow the conversation by turn and copy a single code block.<br>[![Reader showing a formatted reply](docs/images/reader.png)](docs/tour.md#read-a-conversation) |
| **[Change the look](#themes)**<br>Preview eight themes, five divider styles and nine colours live.<br>[![Themes popup previewing Dracula](docs/images/themes.png)](docs/tour.md#change-the-colours) | **[Open Git](#access-git)**<br>Launch GitUI, Lazygit or Tig at the root of the pane's repository.<br>[![GitUI showing two changed files](docs/images/git.png)](docs/tour.md#open-a-git-interface) |

You can also [minimize terminals](#minimize-terminals), [hear a chime](#agent-question-chime) when an agent needs you and [clear one terminal's history](#clear-command-history). The [visual tour](docs/tour.md) shows every feature.

> **Running** reconnects you to the same processes. **Saved** opens fresh Bash shells in the last saved layout. Reopening a workspace never replays old commands.

## Install

Use a Linux desktop with Bash, a UTF-8 terminal with mouse support, tmux 3.4 or later, Zenity, GTK 3.24 development files and a current stable Rust toolchain with Cargo. On Ubuntu or Pop!_OS, install the system dependencies and build from the repository.

```bash
sudo apt install git build-essential pkg-config libgtk-3-dev tmux zenity
git clone https://github.com/lsbjordao/varanda.git
cd varanda
cargo install --locked --path . --force
varanda --version
varanda extra-deps
varanda
```

If Cargo is missing, install [Rust and Cargo](https://rustup.rs/) first. If your shell cannot find Varanda, check that Cargo’s bin directory (usually `~/.cargo/bin`) is on your PATH. Start Varanda directly from your terminal emulator, outside any existing terminal multiplexer.

## Dependencies

**Varanda never installs system packages.** `cargo install` compiles only the Rust crates listed in `Cargo.toml` into a single `varanda` binary. It does not run `apt`, `sudo` or any installer. Each feature is either built into that binary or starts an external program you install with your package manager. Run `varanda extra-deps` to see what is present and what is missing.

### Built into Varanda

These parts are Varanda’s own code. They need no extra program beyond the required ones below.

| Feature | What Varanda does itself |
| --- | --- |
| Workspaces | Picker, saved layouts, autosave, toolbar and menus, terminal IDs and separate Bash histories |
| Agent question chime | Detects new questions in Codex and Claude panes and synthesizes the two-note sound in code. No sound file is shipped. Only the playback goes to an external player. |
| Attachments | The GTK tray window, file chooser, drag and drop, screenshot capture from the clipboard and the private cache. GTK reads clipboard images directly on Wayland and X11, so no clipboard tool is needed. |
| Explorer | The GTK window with the folder tree, tabs, search, syntax highlighting, rendered Markdown and the JSON tree. Git, if installed, only finds the repository root. |
| Reader and Snippets | Markdown rendering, code block extraction, syntax highlighting, the desktop window, the terminal fallback, launch commands and hook handler. Copying text and opening links use external programs. |

### External programs

| Program | Package: apt · dnf · pacman (the command also knows zypper) | Used for | Needed by | If it is missing |
| --- | --- | --- | --- | --- |
| `tmux` 3.4 or later | `tmux` | Panes, sessions, toolbar and popups | **Required** | Varanda cannot run |
| `zenity` | `zenity` | Workspace, folder, rename and confirmation dialogs | **Required** | Varanda cannot run |
| `bash` | `bash` | The shell in every Varanda terminal | **Required** | Varanda cannot run |
| GTK 3.24 | `libgtk-3-dev` and `pkg-config` · `gtk3-devel` · `gtk3`. The runtime library comes with these build packages. | Attachment tray, Reader and Explorer windows | **Required** to build and run | The build fails, or the binary does not start |
| `timeout` | `coreutils` | Time limits on tmux queries and on chime playback | Chime, Reader and Snippets | The chime stays silent and Reader cannot query panes. It is part of every standard Linux install. |
| `paplay`, `pw-play` or `aplay` | `pulseaudio-utils` · `pulseaudio-utils` · `libpulse`<br>`pipewire-bin` · `pipewire-utils` · `pipewire`<br>`alsa-utils` (all three) | Playing the chime. Varanda tries them in this order and stops at the first one that works. One is enough. | Chime | The chime stays silent. `varanda chime test` reports the error. |
| `wl-copy` | `wl-clipboard` | **Copy** in Reader and Snippets on Wayland | Reader and Snippets | Copy shows “Install wl-copy or xclip.” The agent’s own `/copy` still works. |
| `xclip` | `xclip` | **Copy** on X11, and the fallback on Wayland through XWayland | Reader and Snippets | Same as above. One of `wl-copy` or `xclip` is enough. |
| `xdg-open` | `xdg-utils` | Opening links from Reader in your browser | Reader | Links cannot be opened from Reader |
| Git, a Git TUI and a terminal emulator | `git`, one of `gitui`, `lazygit` or `tig`, and your desktop terminal. See [Access Git](#access-git). | Open the active pane’s repository in a separate window | Access Git | Varanda explains which tool is missing |
| Codex CLI or Claude Code | Installed separately, not through Varanda | The agent that runs in the pane | Chime, Reader and Snippets | Not needed for workspaces or Attachments |
| Agent hooks | You merge them by hand into `~/.claude/settings.json` or `~/.codex/hooks.json` | Delivering replies to Reader and Snippets | Reader and Snippets | Reader keeps waiting. See [Reader setup](docs/reader.md). |

On Ubuntu or Pop!_OS, install the optional tools for the chime and Reader with the following command.

```bash
sudo apt install pulseaudio-utils wl-clipboard xclip xdg-utils
```

`paplay` also works on PipeWire desktops through PipeWire’s PulseAudio server, so `pulseaudio-utils` is a safe single choice for the chime.

### Check with `varanda extra-deps`

`varanda extra-deps` lists every program from the table above, grouped by feature, with the path where each was found. It only reads your system. It never installs packages, never asks for `sudo` and never plays a sound.

| Status | Meaning |
| --- | --- |
| `ok` | Found. For hooks, the `varanda snippets ingest` handlers are present. Whether you trusted them in the agent is not checked. |
| `MISSING` | A required program is missing, or tmux is older than 3.4. The command exits with status 1. |
| `missing` | An optional program is absent. Only the feature next to it is affected. |
| `warn` | A whole optional feature is unavailable, for example no audio player at all, or no display session |
| `skip` | The `claude` or `codex` CLI is not on your PATH, so its hooks are not checked |

The command also:

- Reports the display session (Wayland, X11 or none) and checks only the clipboard tools that session can use: `wl-copy` on Wayland, `xclip` on X11 and both under XWayland.
- Shows whether the chime is on or off. Run `varanda chime test` to hear it through your audio output.
- Checks Reader hooks only for agent CLIs on your PATH. It looks for `varanda snippets ingest` in the `SessionStart`, `UserPromptSubmit` and `Stop` events of `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR`). For Codex it looks in `~/.codex/hooks.json` (or `$CODEX_HOME`). It names any event that is still missing. When Codex has no `hooks.json`, it accepts an uncommented handler in `config.toml` but cannot check the events one by one.
- Suggests an install command for known packages when it detects `apt`, `dnf`, `pacman` or `zypper`. The installed Git interfaces and your terminal are listed separately.

Missing optional tools never stop Varanda. Only the feature that needs them shows an error. The exit status is 0 unless a required program is missing.

```text
Agent question chime (optional, currently on)
  ok       timeout        bounds tmux queries and playback (coreutils) (/usr/bin/timeout)
  ok       paplay         audio player, tried in this order (/usr/bin/paplay)
  missing  pw-play        audio player, tried in this order
  missing  aplay          audio player, tried in this order

Reader and Snippets (optional)
  missing  wl-copy        copy text on Wayland (wl-clipboard)
  warn     copy           no clipboard tool: Copy fails; the agent's /copy still works
  ok       xdg-open       open links in the browser (xdg-utils) (/usr/bin/xdg-open)
  ok       claude hooks   ~/.claude/settings.json has all three hooks
  skip     codex          CLI not on PATH; hooks not checked

To install what is missing, run:
  sudo apt install wl-clipboard
```

## Your first workspace

1. Choose **+ New workspace**, name it `Web`, select your project folder and name the first terminal `Server`.
2. Choose **Menu + → New terminal on the right**. Pick a folder and name it `Tests`. Start a command in either pane.
3. Click a pane to focus it. Use **✎** next to the active name to rename it, or **⇄ Swap** to exchange positions with another terminal. Drag a divider to resize.
4. Click **Workspaces** to leave the session running. Select `Web` again to reconnect.

![Workspace picker with Web running and two saved workspaces](docs/images/picker.png)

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
| Browse and read project files in a separate window | **Menu + → Project → Explorer** or **Ctrl+B** then **Shift+E** |
| Open a Git interface in a separate window | **Menu + → Project → Access Git** or **Ctrl+B** then **Shift+G** |
| Add files and screenshots to an agent draft | **📎 Attach** or **Menu + → Attach** while Codex or Claude runs in the active pane, or **Ctrl+B** then **a** |
| Enable or mute the chime across workspaces | **Menu + → Sound for agent questions…** or **Mute agent questions** |
| Start Codex or Claude with Reader in an idle terminal | **Menu + → Start Codex with Reader** or **Start Claude with Reader** |
| Read an opted-in agent response | **F9** or **Menu + → Reader** |
| Copy a single code block | **Menu + → Snippets**, choose a block, then **Copy** |
| Rename the active terminal | **✎** next to its name |
| Exchange two terminals | **⇄ Swap**, then select the other terminal |
| Resize a pane | Drag its divider |
| Reorganize existing terminals | **Arrange side by side**, **Stack vertically** or **Arrange in a grid** |
| Resize the rows of each grid column separately | **Arrange in a grid by columns**. tmux lets only one direction split independently: in **Arrange in a grid**, each row has its own vertical dividers instead |
| Focus on a single terminal | **Maximize or restore** |
| Hide a terminal and keep it running | **Menu + → Minimize terminal** |
| Bring minimized terminals back | **▾ N minimized** on the toolbar, or **Menu + → Restore minimized (N)…** |
| Change colours and dividers | **Menu + → Themes…** |

**Menu +** groups its actions into **Workspace**, **Terminal** and **Project** sections. The title shows the workspace name.

![Menu + open over a workspace, with its Workspace and Terminal sections](docs/images/menu.png)

Varanda saves after layout changes, renames, swaps, minimize and restore, divider releases and returns to the picker. An abrupt exit may lose recent changes. Mouse pointer feedback depends on tmux and your terminal.

### Explorer

Focus a pane and choose **Menu + → Project → Explorer**, or press **Ctrl+B** then **Shift+E**. A separate window opens at the root of the pane’s Git repository, or at the pane’s current directory outside a repository. Each project has one window. Opening it again brings that window forward.

Click a folder to expand it and a file to read it. The file replaces the one in the current tab. To keep both, right-click it and choose **Open in new tab**. A file that is already open keeps its tab. Files changed by an agent or another program reload within about a second and keep your place.

Type in a file to edit it and press **Ctrl+S** to save. Markdown and JSON open rendered, with **Viewer** and **Editor** at the top right to switch between that and the text, as does **Ctrl+E**. New files open ready to type. A **●** marks a tab with unsaved text, and closing it asks first. A click in the tree never replaces an unsaved tab. If another program changes a file you are editing, your text stays and the status line says so. Saving then asks whether to overwrite the file or load it. Files that are not UTF-8 are read-only.

 File type icons are built in and come from [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme) under the [MIT license](src/files/icons/LICENSE). Hidden and Git-ignored files are listed. Only `.git` is left out.

![Explorer editing a Python file with a search, line numbers and an unsaved mark on the tab](docs/images/explorer-editor.png)

| Key | Action |
| --- | --- |
| **Ctrl+F** | Find in the file. **Enter** or **F3** goes to the next match, with **Shift** to the previous one, and **Esc** closes the search |
| **Ctrl+E** | Switch between Viewer and Editor in Markdown and JSON |
| **Ctrl+S** | Save |
| **F2** | Rename or move the item selected in the tree |
| **Delete** | Move the item selected in the tree to the trash |
| **Ctrl+Z**, **Ctrl+Shift+Z** | Undo, redo |
| **Tab**, **Shift+Tab** | Indent, unindent the selected lines |
| **Ctrl+W** | Close the tab |
| **Ctrl+Page Up**, **Ctrl+Page Down** | Switch tabs |

**↗** at the top right opens the current file in the program your desktop uses for that type, such as a PDF reader or a spreadsheet. **Open in default program** in the right-click menu does the same for any file, and opens a folder in your file manager. The program gets the saved file, without unsaved text. This needs `xdg-open`.

The two buttons at the top left create an empty file or a folder inside the selected folder, or next to the selected file. Right-click a row for the same actions there, or the empty space below the tree for the project root. Varanda never overwrites an existing name.

**F2** or **Rename or move…** changes the path of the selected item inside the project. End it with `/` to move into a folder. Open tabs follow, and an existing file is never replaced.

The trash button, **Delete** or **Move to trash…** in the right-click menu removes the selected file or folder after a confirmation. It goes to your desktop’s trash, where you can restore it. On a disk without a trash, Varanda asks again before deleting permanently. Tabs with unsaved text stay open.

JSON files open as a tree. Click a branch to open or close it, or use **Expand all** and **Collapse all** above the tree. Right-click a value to copy it, copy its path in `jq` form, or expand everything inside. **Ctrl+C** copies the selected value. Key order, repeated keys and numbers appear as written. JSON Lines files read as one list, and comments or trailing commas are accepted and reported. An invalid file opens as source with the line of the error. **Editor** switches to the text.

![Explorer showing a JSON file as a collapsible tree](docs/images/explorer-json.png)

Markdown files open rendered, with headings, lists, tables, quotes and highlighted code. **Editor** switches to the original text. **Copy** at the top right of a code block copies it. Click a link to open another project file in the same tab, or hold **Ctrl** for a new one. Web links open in your browser, and links that leave the project are refused. Images appear as links. Diagrams, formulas and HTML are not rendered. A file too complex to render opens as source.

Binary files, files over 5 MiB and files with extremely long lines show a notice instead of their contents. Syntax colours stop at 1 MiB. The window stays open when you end the workspace. After an upgrade, run `varanda --reload` to enable the shortcut in running workspaces.

### Access Git

Focus a pane in a Git working tree and choose **Menu + → Project → Access Git**, or press **Ctrl+B** then **Shift+G**. Varanda checks your PATH for [GitUI](https://github.com/gitui-org/gitui), [Lazygit](https://github.com/jesseduffield/lazygit) and [Tig](https://jonas.github.io/tig/). If it finds one, it opens directly. If it finds several, choose one each time or select **Cancel** to return to your pane.

The selected interface opens at the repository root, even when the pane is in a subdirectory. Your desktop arranges the new terminal window. The pane keeps running and the separate window stays open when you end the workspace.

Install Git and at least one supported interface. For example, you can install GitUI with Cargo.

```sh
cargo install gitui --locked
varanda extra-deps  # Check Git, detected interfaces and the terminal under Access Git
```

Varanda looks for `xdg-terminal-exec` or `x-terminal-emulator` first. It can also launch COSMIC Terminal, GNOME Terminal, Ptyxis, Konsole, Xfce Terminal, Kitty, Alacritty, foot or xterm directly.

### Themes

**Menu + → Themes…** opens a small popup with three lists. Each change shows at once on the toolbar and the dividers behind the popup.

![Themes popup with Dracula selected and already applied to the toolbar](docs/images/themes.png)

| List | Choices |
| --- | --- |
| **Theme** | Toolbar colours: **Varanda** (default), **Nord**, **Dracula**, **Gruvbox**, **Solarized Dark**, **Monokai**, **Tokyo Night** and **Catppuccin Mocha** |
| **Dividers** | **Lines** (default), **Soft lines**, **Lines in a gutter**, **Soft lines, active title only** and **Soft band without lines**. All but **Lines** use a wider title with the active terminal’s name highlighted. |
| **Divider colour** | **Theme colour** (default) or **Blue**, **Teal**, **Green**, **Amber**, **Rose**, **Purple**, **Cyan**, **Orange** and **Pink** |

Use **↑ ↓** to preview, **Tab** or **← →** to switch lists, **Enter** to keep the choice and **Esc** or **q** to return to the saved one. Closing the terminal or detaching while the popup is open also undoes the preview. In a window narrower than 80 columns, the popup shows one list at a time with the list names as tabs. Below 40×14 it asks you to enlarge the window or use the shell commands. The choice applies to every workspace and survives `varanda --reload` and restarts. Themes change only Varanda’s toolbar and dividers. Your terminal’s own colours and font stay as they are.

The divider colours are a fixed, tested set rather than free choice. Each has a clear hue, unlike the greys terminals use for text, and at least 3:1 contrast with every theme’s background, the WCAG minimum for interface elements. A divider colour paints the inactive terminals’ dividers. The active terminal keeps the theme’s highlight, so focus stays easy to spot. In **Soft lines, active title only**, every divider takes the colour and the title alone marks focus. In **Soft band without lines**, the colour only tints the band, so terminal titles drawn on it stay readable at 3:1 or more.

The same choices are available from the shell:

```bash
varanda themes list          # also: status, or a name such as nord
varanda borders gutter       # divider style; list and status work too
varanda borders color teal   # divider colour; theme restores the default
```

Choosing a default removes its saved file.

**Pane padding.** tmux has no padding option, so text normally touches the divider. With tmux 3.6 or later, Varanda keeps a blank column at the left of every terminal. It is an always-on tmux scrollbar drawn in the terminal’s own colours, with its clicks turned off. tmux 3.4 and 3.5 ignore it, and `varanda extra-deps` reports `missing  pane padding`. For space at the window’s outer edges, use your terminal emulator’s padding setting.

### Minimize terminals

**Minimize terminal** takes the active terminal off the screen without stopping it. Its program keeps running and the question chime still sounds for it. Reader, Snippets and Attach act on the terminal on screen, so use them after restoring it. The other terminals share the freed space. The last terminal on screen cannot be minimized. The item appears after `varanda --reload` has loaded the current toolbar.

![Toolbar with the 1 minimized button after hiding the Tests terminal](docs/images/minimized.png)

While any terminal is minimized, the toolbar shows **▾ N minimized**. Click it, or choose **Menu + → Restore minimized (N)…**, then pick one terminal or **All terminals**. A restored terminal opens beside the active one and takes the focus. When the last one returns, Varanda reapplies the layout and positions you had before the first minimize, provided the workspace has the same terminals. If you added or closed terminals in between, or reopened the workspace, the restored terminals stay where they were split in, beside the active one. A crowded window is first evened out into a grid.

- **End and reopen** — Minimized terminals are saved with the workspace. They reopen minimized, and the picker lists them as `Name (program, minimized)`. As with every saved terminal, reopening starts a fresh shell.
- **Closing the last terminal on screen** — **Close terminal** first brings the minimized terminals back, then closes the chosen one. The workspace keeps running.
- **The last shell on screen exits** — A minimized terminal takes its place on screen automatically.
- **tmux keys** — Reaching a hidden window with tmux’s own window keys switches straight back. Windows created with tmux keys are outside Varanda: they are neither counted as minimized nor saved.

Each minimized terminal waits in its own hidden tmux window. Workspace files that contain minimized terminals add a sixth `min` field to those lines. Older Varanda versions cannot open such files; restore all terminals before downgrading.

## Agent question chime

Choose **Menu + → Sound for agent questions…** to hear a short two-note bell when Codex CLI or Claude Code asks a question or requests approval. The setting applies to all Varanda workspaces, including detached sessions. It works with agents that are already running.

| Command | Effect |
| --- | --- |
| `varanda chime test` | Play the sound once |
| `varanda chime on` | Enable alerts and remember the preference |
| `varanda chime status` | Show the saved preference |
| `varanda chime off` | Mute alerts, also available from **Menu + → Mute agent questions** |

**Off by default.** While enabled, one local monitor checks up to 20 visible lines near the cursor or the bottom of the pane about four times a second in recognized local agent panes. It looks for interactive questions, approval dialogs and replies ending in a question mark. It keeps process identifiers and duplicate detection state between checks. No screen text is saved or sent.

The monitor skips questions already visible at startup, ordinary shell panes and tmux copy mode. Each newly detected dialog gets a chime. If two panes ask at once, the sounds play in sequence. Moving between options in the same dialog stays quiet. Detection depends on the CLI layout and wording. Long replies, translations and brief prompts can be missed. Reopening an identical dialog between two checks can look like a single request. An example question can also trigger an alert.

## Attachments

1. Focus the pane containing your draft. Click **📎 Attach** next to **Menu +**, or press **Ctrl+B**, release both keys and press lowercase **a**. **F12 → Attach** also works. **📎 Attach** and the menu entry appear only while Codex or Claude runs in the active pane. The shortcut works in any pane.
2. Drop local files, choose **Add files…** or press **Ctrl+V** inside the window after each screenshot. Each paste keeps a separate full-resolution capture. Varanda leaves the system clipboard unchanged.
3. Review thumbnails and sizes, use the arrows to reorder items or **×** to remove one. Closing the window keeps the pending tray for that terminal.
4. Choose **Paste into terminal**. Check the image markers in Codex or Claude Code, finish your draft and submit it yourself. Other files are path references. Bash asks before inserting shell-quoted paths.

![Attachments tray with two pasted screenshots and a JSON file](docs/images/attachments.png)

Original files stay in place. Varanda keeps clipboard captures in a private cache. The default seven-day retention applies to orphaned captures. Pending items and files needed by a live pane stay protected. Run `varanda attachments clean` to remove eligible orphans immediately.

See [Attachments setup, privacy and compatibility tests](docs/attachments.md) for supported prompts, retention and troubleshooting.

## Optional Reader and Snippets

**F9** opens Reader in a separate desktop window. Click back in any terminal to keep working while Reader stays open. Drag an edge or corner to resize it. Close with **×**. Reader and Snippets share the last window size for that terminal.

Reader opens the pane’s conversation at the latest turn. Scroll up for earlier questions and replies, or press **[** and **]** to jump between turns. Use **Rendered** for formatted Markdown, **Snippets** for code grouped by turn and **Raw** for original Markdown. Press **Tab** to switch views. New replies appear on **Refresh**. If GTK cannot reach a display, Varanda falls back to the tmux popup, where **Esc** closes it.

![Snippets listing code blocks from two turns, each with a Copy button](docs/images/snippets.png)

**Off by default.** Prompts and replies may contain secrets. A Reader launch keeps submitted prompts and final replies received through hooks during that run. A Snippets-only launch keeps just fenced code and turn numbers. Neither imports old transcripts. The private runtime history expires after 30 minutes of inactivity and drops the oldest turns if the file would exceed 13 MiB. A clipboard manager may keep a copy longer. No background service is required.

Read [setup, permissions and rollback](docs/reader.md) before enabling hooks. After setup, choose one launch command for a new local session in a Varanda pane.

```bash
varanda snippets launch codex
varanda reader launch claude
```

At an idle prompt, **Menu + → Start Codex with Reader** or **Start Claude with Reader** types `varanda reader launch codex` or `claude` into the active pane and runs it. Type the command yourself to add CLI arguments or to start a blocks-only run. Varanda adds `--no-daemon` to Codex in both cases.

Reader and Snippets appear in **Menu +** only in a pane running a launched agent. **F9** opens the default view there. Once that agent exits and the pane is back at its own Bash prompt, the next **Menu +** clears the old run and offers the start items again. Both launch modes accept either CLI. Existing unwrapped sessions stay outside the integration. See the [PTY snapshots](docs/reader-snapshots.md) and [validation report](docs/reader-validation.md) for current test coverage. End-to-end support for the installed CLIs remains experimental. Use the agent’s own `/copy` if a response is unavailable.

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

Varanda uses a separate tmux server named `varanda` and one tmux window per workspace, plus one hidden window per [minimized terminal](#minimize-terminals). Create panes through Varanda so each gets a stable terminal ID, a separate history and its own attachment tray.

| Local path | Contents |
| --- | --- |
| `$XDG_CACHE_HOME/varanda/attachments/` | Private per-terminal trays and clipboard captures. Defaults to `~/.cache/varanda/attachments/` |
| `~/.config/varanda/reader/<id>.size` | Desktop Reader width and height for each terminal |
| `~/.config/varanda/files.size` | Last width and height of the Explorer window |
| `~/.config/varanda/chime` | Presence of this file enables the question chime |
| `~/.config/varanda/theme`, `borders`, `border-color` | The chosen theme, divider style and divider colour. Absent means the default. |
| `$XDG_RUNTIME_DIR/varanda-reader/` | Opted-in prompts and final replies or code blocks by turn. Access expires after 30 minutes of inactivity |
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

Run `varanda --reload` to refresh the toolbar if the `varanda` server is already running. Otherwise, start `varanda` normally. After an upgrade, a running picker now asks the replacement executable to reload the toolbar and question chime. When upgrading from an older picker without this fix, detach, close that picker once and launch `varanda` again. The running workspaces stay open.

- **Start Codex/Claude with Reader missing** — These items appear only at the pane’s own idle Bash prompt. They are hidden while any program runs there, including a Codex or Claude started without Reader. Exit that program first, or type `varanda reader launch claude` yourself. A nested shell, such as `bash` started inside the pane, also hides them.
- **Attach missing** — It appears only while Codex or Claude runs in the active pane. After an update, run `varanda --reload` from a separate shell. This updates the running tmux toolbar without restarting your CLI. Narrow windows show **Attach** without the icon.
- **Missing folder** — Restore the saved path before reopening the workspace. An interrupted restore can leave a partial session.
- **Launcher closed unexpectedly** — Run `tmux -L varanda list-sessions`. To reconnect directly to the example workspace, use `tmux -L varanda attach-session -t Web`.
- **A feature does nothing** — Run `varanda extra-deps` to find a missing player, clipboard tool or agent hook.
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
bash tests/extra_deps.sh target/debug/varanda
python3 tests/minimize.py target/debug/varanda
python3 tests/themes.py target/debug/varanda
bash tests/files.sh target/debug/varanda
```

The Explorer test needs `broadwayd` (`libgtk-3-bin` on Ubuntu) and `dbus-run-session`. It draws on a private display, never on your desktop.

The upgrade regression uses temporary command doubles. The history test requires Python 3 and pexpect. It runs Bash in a temporary terminal with a simulated tmux identity. The tmux tests create separate servers. The chime test uses simulated agents and silent audio players. The Attachments test uses Xvfb, xclip, xwininfo, libXtst and Python 3. The dependency check test runs `varanda extra-deps` against stub programs on a private PATH and HOME. The themes test attaches a client to a private tmux server and drives the live popup with arrow keys. The minimize test drives a private tmux server through minimize, restore, Close terminal, End workspace, reopening from the picker and a shell exit. See [the test matrix](docs/attachments.md#reproducing-the-tests) for Wayland and optional CLI checks. For a desktop smoke test, create a disposable workspace, split it, rename and swap panes, then drag the divider. Detach and reconnect. End the workspace and reopen it to check paths, layout and separate histories.
