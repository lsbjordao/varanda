# Visual tour

Every Varanda feature in pictures, from opening a workspace to copying code out of an agent reply. The [README](../README.md) covers installation and the full reference.

The screenshots show the real program running in an isolated desktop with a small example project. The agent is a stand-in that prints a sample conversation, so your Codex CLI or Claude Code will look different inside its pane. Window frames, fonts and dialog colours follow your own desktop.

**Workspaces:** [Pick](#pick-a-workspace) · [Work](#work-in-named-terminals) · [Menu +](#find-every-action-in-menu-) · [Rename](#rename-a-terminal) · [Swap](#swap-two-terminals) · [Minimize](#minimize-and-restore) · [Themes](#change-the-colours) · [Clear history](#clear-one-terminals-history)

**Project:** [Read Markdown](#read-markdown) · [Browse JSON](#browse-json) · [Edit](#edit-and-search) · [Manage files](#manage-files) · [Access Git](#open-a-git-interface)

**Agents:** [Menu](#agent-actions) · [Attachments](#attach-files-and-screenshots) · [Reader](#read-a-conversation) · [Snippets](#copy-a-code-block) · [Chime](#hear-when-an-agent-asks)

## Workspaces and terminals

### Pick a workspace

Run `varanda` to see your workspaces. **Running** reconnects you to the same processes. **Saved** opens fresh shells in the last layout. Rename and remove actions are at the end of the list.

![Workspace picker listing API and Field-Notes as Saved and Web as Running, with the terminals of each](images/picker.png)

### Work in named terminals

Each pane has a name and shows its current program. Click a pane to focus it and drag a divider to resize. **Workspaces** at the top left returns to the picker while everything keeps running.

![Workspace with a Python server, a test run and a shell in three named panes under the Varanda toolbar](images/workspace.png)

### Find every action in Menu +

Click **Menu +** or press **F12**. Actions are grouped into **Workspace**, **Terminal** and **Project**, and apply to the active pane. Scroll for the rest of the list.

![Menu + open over the workspace, showing layout, theme, rename and new terminal actions](images/menu.png)

### Rename a terminal

Click **✎** next to the active name. Names accept up to 32 ASCII letters, digits, underscores and hyphens.

![Terminal name dialog with the current name, Shell, selected](images/rename.png)

### Swap two terminals

Click **⇄ Swap**, then choose the terminal to trade places with. Both programs keep running.

![Swap positions dialog asking which terminal to exchange with Shell](images/swap.png)

### Minimize and restore

**Menu + → Minimize terminal** takes a terminal off the screen without stopping its program. The toolbar counts the hidden ones.

![Workspace after minimizing Tests, with the 1 minimized button on the toolbar](images/minimized.png)

Click **▾ 1 minimized** and choose one terminal or **All terminals**.

![Restore minimized terminals dialog offering All terminals or Tests](images/restore.png)

### Change the colours

**Menu + → Themes…** previews each toolbar theme, divider style and divider colour behind the popup as you move. **Enter** keeps the choice and **Esc** undoes it.

![Themes popup with Dracula selected and its purple already applied to the toolbar](images/themes.png)

### Clear one terminal's history

`varanda clear` deletes the Bash history of the current terminal only, after you confirm.

![Tests terminal asking whether to delete its command history](images/clear.png)

## Explorer and Git

Open Explorer with **Ctrl+B** then **Shift+E**, or **Menu + → Project → Explorer**. It opens at the root of the pane's Git repository, in its own window.

### Read Markdown

Markdown opens rendered, with links, tables and a **Copy** button on each code block. **Editor** switches to the text.

![Explorer showing a project tree and a rendered README with a table and a highlighted Python block](images/explorer-markdown.png)

### Browse JSON

JSON opens as a tree. Click a branch to open or close it. Right-click a value to copy it or its `jq` path.

![Explorer showing trees.json as a collapsible tree with Expand all and Collapse all](images/explorer-json.png)

### Edit and search

Type to edit and press **Ctrl+S** to save. A **●** marks unsaved text. **Ctrl+F** searches the file.

![Explorer editing store.py with a search for trees, line numbers and an unsaved mark on the tab](images/explorer-editor.png)

### Manage files

Right-click the tree to open a file in a new tab or in its default program, create, rename, move, or send to the trash.

![Explorer context menu with open, new file, new folder, rename and trash actions](images/explorer-menu.png)

### Open a Git interface

**Ctrl+B** then **Shift+G** opens the pane's repository in GitUI, Lazygit or Tig, in a separate terminal window. Varanda finds the one you have installed.

![GitUI open at the repository root with two changed files and a diff](images/git.png)

## Working with agents

These features are optional and work with local Codex CLI and Claude Code sessions.

### Agent actions

While an agent runs in the active pane, **📎 Attach** appears on the toolbar and in **Menu +**. **Reader** and **Snippets** also appear if you started the agent with Reader.

![Menu + in an agent pane with Attach, Reader, Snippets, sound, Explorer and Access Git](images/menu-agent.png)

### Attach files and screenshots

Drop files, choose **Add files…** or press **Ctrl+V** after each screenshot. Reorder them, then choose **Paste into terminal**. Varanda never submits the prompt for you.

![Attachments tray with two pasted screenshots and a JSON file ready to paste into the Shell terminal](images/attachments.png)

See [Attachments](attachments.md) for supported prompts, privacy and retention.

### Read a conversation

Press **F9** to read prompts and replies in a separate window, by turn. **Raw** shows the original Markdown.

![Reader showing a prompt and a formatted reply with a table and a code block](images/reader.png)

Reader is off by default and needs a one-time hook setup. See [Reader](reader.md).

### Copy a code block

**Snippets** lists only the code, grouped by turn. Each block has its own **Copy** button.

![Snippets view with Python and Bash blocks from two turns, each with a Copy button](images/snippets.png)

### Hear when an agent asks

**Menu + → Sound for agent questions…** plays two short notes when an agent asks a question or requests approval, in any workspace. It is off until you confirm.

![Confirmation explaining what the question chime checks before enabling it](images/chime.png)
