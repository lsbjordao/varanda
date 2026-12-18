# Release notes

## v0.1.0

First public release of Varanda for Linux desktops.

- Create named workspaces and choose a starting directory for each Bash terminal.
- Rename, swap, resize and arrange running terminals from the toolbar and menu.
- Detach and reconnect while commands continue in tmux.
- Restore saved layouts and separate command histories after a session ends.
- Run `varanda clear` to delete one terminal’s Bash command history after confirmation.
- Reload toolbar bindings after an upgrade. The launcher remembers its installation path when the executable is replaced.

This release requires a graphical session for Zenity dialogs. Restoring a stopped workspace starts fresh shells. It does not restart applications.
