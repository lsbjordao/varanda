# Release notes

## Unreleased

- Add a GTK attachment tray per terminal with file selection, drag and drop, cumulative screenshots and ordered paste into a running prompt.
- Add an optional two-note chime for questions and approval requests in local Codex and Claude Code panes.
- Add opt-in Reader and Snippets popups for agent replies and fenced code blocks.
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
