# Release notes

## Unreleased

- Add a GTK attachment tray per terminal with file selection, drag and drop, cumulative screenshots and ordered paste into a running prompt.
- Add an optional two-note chime for questions and approval requests in local Codex and Claude Code panes.
- Add opt-in Reader and Snippets popups for agent replies and fenced code blocks.
- Add `varanda extra-deps` to report the external programs and agent hooks each feature needs, with an install command for the missing packages. Varanda still never installs packages itself.
- Fix **Menu +** hiding **Start Codex/Claude with Reader** after a Reader run ended in that pane. The pane kept the old run’s mark, so the menu still showed Reader and Snippets.
- Add **Minimize terminal**: hide a terminal while its program keeps running, then restore one or all from **▾ N minimized** on the toolbar or **Menu +**. The original layout returns with the last one. Minimized terminals are saved and reopen minimized.
- Add **Menu + → Themes…**: pick a toolbar theme, a divider style and a divider colour with a live preview in a popup. Eight themes, five divider styles and a curated set of high-contrast colours. Also available as `varanda themes` and `varanda borders`. The default look is unchanged.
- Add a one-column padding at the left of every terminal on tmux 3.6 or later, so text no longer touches the divider. Older tmux keeps the previous look.
- Group **Menu +** into **Workspace**, **Terminal** and **Project** sections. The dialog title now names the workspace.
- Add **Project → Access Git** (**Ctrl+B** then **Shift+G**) to open the active pane’s repository in a separate terminal window. Choose among installed Git interfaces (GitUI, Lazygit and Tig). A single installed interface opens directly.
- Add **Project → Explorer** (**Ctrl+B** then **Shift+E**): browse the active pane’s project in a separate desktop window, with a folder tree, tabs (right-click a file to open it in a new one), file type icons, rendered Markdown with a copy button on code blocks, a collapsible JSON tree, actions to create, rename, move or trash files and folders or open them in their default program, line numbers, syntax highlighting, search, simple editing and automatic reload. This binding replaces tmux’s own “spread panes evenly”.
- Fix terminals trading places when a saved workspace with three or more of them was reopened.
- Use the tmux socket `varanda`. Existing sessions on `varanda-v2` remain on that server. See the [upgrade instructions](README.md#update-and-troubleshoot) before reopening saved workspaces.

Building this version also requires GTK 3.24 development files and pkg-config.

## v0.1.0

First public release of Varanda for Linux desktops.

- Create named workspaces and choose a starting directory for each Bash terminal.
- Rename, swap, resize and arrange running terminals from the toolbar and menu.
- Detach and reconnect while commands continue in tmux.
- Restore saved layouts and separate command histories after a session ends.
- Run `varanda clear` to delete one terminal’s Bash command history after confirmation.
- Reload toolbar bindings after an upgrade. The launcher remembers its installation path when the executable is replaced.

This release requires a graphical session for Zenity dialogs. Restoring a stopped workspace starts fresh shells. It does not restart applications.
