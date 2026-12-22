# Varanda Reader

Reader runs on demand in a local Linux tmux 3.4+ client. It shows submitted prompts and final replies from the main agent in that pane, in chronological order. The [validation report](reader-validation.md) lists the parts verified on real CLIs and the remaining checks. See [terminal snapshots](reader-snapshots.md) for all three views.

![Reader window showing a prompt and a formatted reply with a table and a code block](images/reader.png)

## Choose what to retain

The integration starts **off**. A hook alone grants no permission to store data. Launching an agent through one of the commands below grants permission for that run only.

Start the CLI normally to keep collection off. To enable it, choose one of the following modes in a Varanda shell. Substitute `claude` for `codex` if needed. Extra arguments go directly to the CLI.

### Reader

Keep submitted prompts and final assistant Markdown, including prose, links and code.

```sh
varanda reader launch codex
```

### Snippets only

Keep complete fenced code blocks and language names grouped by turn. Prompts and prose stay out of the runtime file.

```sh
varanda snippets launch codex
```

Each submitted prompt starts a numbered turn. Earlier turns stay available while a reply is pending. A new launch starts empty, even when resuming a saved agent session. Neither mode reads agent transcripts, intermediate updates, tool output or subagent messages. Compaction and resuming the same session within the same run preserve the history. Clearing or switching sessions discards it.

**Consider secrets before opting in.** The conversation and binding metadata live under `$XDG_RUNTIME_DIR/varanda-reader` (0700, files 0600). The directory must be a private, canonical path owned by you. Other programs running as you have the same filesystem privileges. Reader does not defend against a compromised account. Stored prompts, code and Markdown are plaintext. Clipboard managers, the terminal emulator and each agent have independent retention policies.

The history expires 30 minutes after the last accepted prompt or final reply. Opening the window does not extend access. If the runtime file would exceed 13 MiB, Varanda removes the oldest whole turns and displays a notice. The remaining turns keep their original numbers. The viewer checks for revocation and expiry at most a second apart while idle and validates again before copying. The Bash wrapper requests cleanup when a launched CLI exits. Direct executable calls, crashes or a closed terminal can leave files until a later operation, explicit cleanup or runtime teardown. There is no background sweeper or guarantee of physical erasure at the deadline. Reader data never enters a layout or Varanda history file. Your shell may record the launch command and its arguments.

## Configure a local CLI

1. Use a current build of Varanda. In an already running Varanda installation, `varanda --reload` updates the toolbar. In an older Bash pane, load the new helper with `source ~/.config/varanda/clear.bash`. Neither step enables collection. Use a new agent session when convenient.
2. Install `wl-copy` (wl-clipboard) on Wayland or `xclip` on X11 for Copy. On Wayland without `wl-copy`, Copy falls back to `xclip` through XWayland. Reading works without them. The integration uses Linux procfs, GNU `timeout` and the same tmux installation as the launcher.
3. Review the example for the selected provider below. Adjust the executable path if installed elsewhere. **Merge** the three event arrays into your existing hooks, keeping every existing entry. Add only missing handlers. An existing `snippets ingest` handler serves both modes. Keep these hooks synchronous.
4. Start the selected CLI with one of the launch commands above, or at an idle Varanda prompt choose **Menu + → Start Codex with Reader** or **Start Claude with Reader**. The menu types the same command into the active pane. Reader starts with the next successfully delivered prompt. Opening Reader cannot upgrade a blocks-only run.

### Codex CLI

Use the [Codex JSON example](reader/codex.json) in `$CODEX_HOME/hooks.json` (normally `~/.codex/hooks.json`). Review and trust the exact commands in `/hooks` as described in the [Codex hooks reference](https://developers.openai.com/codex/hooks/). Trust changes may require another session start. Varanda starts Codex with `--no-daemon`, because hooks run by the shared background server lack the pane and launch identity and are ignored. Avoid duplicating hooks already present in `config.toml` or a project. Do not bypass trust for normal use.

### Claude Code

Merge the [Claude JSON example](reader/claude.json) into `~/.claude/settings.json` or the equivalent user settings in the chosen config directory. Review the hooks and project trust in Claude Code. Use a local session with command hooks enabled. Bare mode and managed settings can suppress user hooks. See the [Claude Code hooks reference](https://code.claude.com/docs/en/hooks). Empty input disables response access. This happened in the isolated test environment.

## Keep Reader open

On a graphical desktop, Reader and Snippets open in an independent GTK window. Click a terminal to continue typing. Changing focus, switching terminals or pressing **Esc** leaves the window open and bound to its original terminal. Close it with **×**. With a desktop session bus, opening Reader or Snippets again for the same terminal brings its window forward and selects the requested view.

Drag a window edge or corner to resize it. Closing saves the last non-maximized width and height in `~/.config/varanda/reader/<id>.size`. This file contains only the dimensions. Each terminal has a stable identifier, so renaming or swapping terminals preserves their sizes. Reader and Snippets share one size per terminal. The desktop window does not alter tmux pane sizes or saved layouts.

If GTK cannot connect to a display, Varanda uses the terminal popup. In this fallback, **Esc** or **×** closes the popup and you must close it to work in the same client.

## Read and copy

**Menu +** and **F12** list the same entries for the active pane: **Reader** and **Snippets** in a Reader run, only **Snippets** in a blocks-only run, and neither when the pane has no opted-in agent. Select **Reader** for Rendered or **Snippets** to go straight to code. **F9** opens the first entry for the active pane: Rendered in a Reader run, Snippets in a blocks-only run. **Menu +** marks that entry with **(F9)**. In other panes F9 reaches the program as usual. Reader opens at the latest turn. The title shows the turn position, agent, pane label, latest UTC receipt time and block position when available.

**Rendered** and **Raw** show the prompt as plain text followed by the agent’s reply. **Snippets** starts in **All** when there are multiple turns. Each turn has a numbered divider, including turns without code. Block numbering restarts at one in each turn. Click a turn to select it. Keyboard copy and link shortcuts apply to the selected turn. Each block’s **Copy** button always copies that block.

![Snippets view with code blocks grouped under Turn 1 and Turn 2](images/snippets.png)

| Control | Action |
| --- | --- |
| Click a tab, Tab or Shift+Tab | Change views and keep each scroll position |
| Up, Down, Page Up, Page Down or mouse wheel | Scroll the conversation or the single selected block |
| **[** and **]** or click **‹** and **›** in the title | Select the previous or next turn |
| Home or End | Jump to the start or end of the conversation, or of the current block in single-block view |
| Left, Right or click a block | Choose the block to copy |
| All or a, in Snippets | Switch between blocks grouped by turn and a single block |
| Copy, Enter or c | Copy the selected block. In Raw the keyboard copies Markdown |
| Copy Markdown or m | Copy the selected assistant reply without the prompt or dividers |
| Click a link or its URL | Open an HTTP(S) link in the default browser with `xdg-open` |
| u, then y, or Copy URL | Locate a link, then copy its HTTP(S) destination. **o** opens the located link |
| Refresh or r | Load the updated conversation at the newest turn |
| × | Close Reader |

Snippets uses a compact selector in narrow windows. A new response leaves the open snapshot in place and shows **New response available**. Changing sessions, losing the agent, downgrading, revoking or expiring invalidates that snapshot. Use `NO_COLOR` in the server environment for monochrome styles.

**Copy fidelity.** Full Markdown keeps the original UTF-8 text and line endings. A block excludes its fences and Markdown list, quote and fence indentation. CRLF becomes LF in blocks. Tabs, shell prompts, Unicode, trailing spaces, blank lines and final body newlines survive. Soft wrapping and highlighting are visual only. An incomplete fence is never copied. Control characters such as ESC, NUL, stray CR and directional overrides are shown inertly and prevent copying that selection. Only successful clipboard process completion shows **Copied**. No code is sent to the pane, a shell, a tmux buffer or OSC 52.

## Diagnose and reverse

Run `varanda reader status` in a Varanda shell, or `varanda reader status %3` from a second terminal for a specific live pane. Find pane numbers with `tmux -L varanda list-panes -a -F '#{pane_id} #{@label}'`. Status omits content, paths and session IDs. If it reports waiting, run `varanda extra-deps` to see which hook events are missing, then check all three hooks, the CLI environment, startup trust and the chosen launch command. An interrupted turn can remain pending until the next prompt. When unavailable, manually use [Codex /copy](https://learn.chatgpt.com/docs/developer-commands) or [Claude /copy](https://code.claude.com/docs/en/commands).

These operations affect **all opted-in runs in this runtime directory** and leave agents running.

### Switch to Snippets only

Delete all Reader conversations and collect only code starting with the next prompt.

```sh
varanda reader blocks
```

### Revoke access

Delete runtime records and revoke the current runs. Launching through Varanda again is a new opt-in.

```sh
varanda reader off
```

For permanent removal, revoke first, remove only the command entries you added to the provider settings, then run the normal CLI commands. Existing agent sessions can finish without interruption. Clear the system clipboard separately if needed.
