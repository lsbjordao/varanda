# Varanda Reader

Reader runs on demand in a local Linux tmux 3.4+ client. It shows the last final message delivered by the main agent in that pane. The [validation report](reader-validation.md) lists the parts verified on real CLIs and the remaining checks. See [terminal snapshots](reader-snapshots.md) for all three views.

## Choose what to retain

The integration starts **off**. A hook alone grants no permission to store data. Launching an agent through one of the commands below grants permission for that run only.

| Command in a Varanda shell | Data available to the popup |
| --- | --- |
| `codex` or `claude` | Off. No collection by Varanda |
| `varanda snippets launch codex` | Only complete fenced code blocks and language names |
| `varanda reader launch codex` | The entire next final assistant message, including prose and links |

Substitute `claude` for `codex` in either launch command. Additional arguments go directly to the CLI. A resumed session starts empty. A prompt marks the response pending. A final message replaces the previous one, even if it has no code. No transcripts or earlier answers are imported.

**Consider secrets before opting in.** The latest data and binding metadata live under `$XDG_RUNTIME_DIR/varanda-reader` (0700, files 0600). The directory must be a private, canonical path owned by you. Other programs running as you have the same filesystem privileges. Reader does not defend against a compromised account. Stored code and full Markdown are plaintext. Clipboard managers, the terminal emulator and each agent have independent retention policies.

Access expires 30 minutes after ingestion. The visible popup checks for revocation and expiry at most a second apart while idle and validates again before copying. The Bash wrapper requests cleanup when a launched CLI exits. Direct executable calls, crashes or a closed terminal can leave files until a later operation, explicit cleanup or runtime teardown. There is no background sweeper or guarantee of physical erasure at the deadline. Reader data never enters a layout or Varanda history file. Your shell may record the launch command and its arguments.

## Configure a local CLI

1. Use a current build of Varanda. In an already running Varanda installation, `varanda --reload` updates the toolbar. In an older Bash pane, load the new helper with `source ~/.config/varanda/clear.bash`. Neither step enables collection. Use a new agent session when convenient.
2. Install `wl-copy` (wl-clipboard) on Wayland or `xclip` on X11 for Copy. On Wayland without `wl-copy`, Copy falls back to `xclip` through XWayland. Reading works without them. The integration uses Linux procfs, GNU `timeout` and the same tmux installation as the launcher.
3. Review the example for the selected provider below. Adjust the executable path if installed elsewhere. **Merge** the three event arrays into your existing hooks, keeping every existing entry. Add only missing handlers. An existing `snippets ingest` handler serves both modes. Keep these hooks synchronous.
4. Start the selected CLI through the launch command in the table, or at an idle Varanda prompt choose **Menu + → Start Codex with Reader** or **Start Claude with Reader**. The menu types the same command into the active pane. Reader starts with the next successfully delivered response. Opening Reader cannot upgrade a blocks-only run.

### Codex CLI

Use the [Codex JSON example](reader/codex.json) in `$CODEX_HOME/hooks.json` (normally `~/.codex/hooks.json`). Review and trust the exact commands in `/hooks` as described in the [Codex hooks reference](https://developers.openai.com/codex/hooks/). Trust changes may require another session start. Varanda starts Codex with `--no-daemon`, because hooks run by the shared background server lack the pane and launch identity and are ignored. Avoid duplicating hooks already present in `config.toml` or a project. Do not bypass trust for normal use.

### Claude Code

Merge the [Claude JSON example](reader/claude.json) into `~/.claude/settings.json` or the equivalent user settings in the chosen config directory. Review the hooks and project trust in Claude Code. Use a local session with command hooks enabled. Bare mode and managed settings can suppress user hooks. See the [Claude Code hooks reference](https://code.claude.com/docs/en/hooks). Empty input disables response access. This happened in the isolated test environment.

## Read and copy

**Menu +** and **F12** list the same entries for the active pane: **Reader** and **Snippets** in a Reader run, only **Snippets** in a blocks-only run, and neither when the pane has no opted-in agent. Select **Reader** for Rendered or **Snippets** to go straight to code. **F9** opens the first entry for the active pane: Rendered in a Reader run, Snippets in a blocks-only run. **Menu +** marks that entry with **(F9)**. In other panes F9 reaches the program as usual. The title shows the agent, pane label, UTC receipt time and block position when available.

| Control | Action |
| --- | --- |
| Click a tab, Tab or Shift+Tab | Change views and keep each scroll position |
| Up, Down, Page Up, Page Down, Home, End or mouse wheel | Navigate the current view |
| Left, Right or click a block | Choose the block to copy |
| All or a, in Snippets | List every block in one scrolling view, or return to one block at a time |
| Copy, Enter or c | Copy the selected block. In Raw the keyboard copies Markdown |
| Copy Markdown or m | Copy the exact source in Rendered or Raw |
| Click a link or its URL | Open an HTTP(S) link in the default browser with `xdg-open` |
| u, then y, or Copy URL | Locate a link, then copy its HTTP(S) destination. **o** opens the located link |
| Refresh or r | Explicitly load the latest response |
| × or Esc | Close the popup |

Resize a popup smaller than 30 × 10 cells. Snippets uses a compact selector in narrow windows. A new response leaves the open snapshot in place and shows **New response available**. Changing sessions, losing the agent, downgrading, revoking or expiring invalidates that snapshot. Use `NO_COLOR` in the server environment for monochrome styles.

**Copy fidelity.** Full Markdown keeps the original UTF-8 text and line endings. A block excludes its fences and Markdown list, quote and fence indentation. CRLF becomes LF in blocks. Tabs, shell prompts, Unicode, trailing spaces, blank lines and final body newlines survive. Soft wrapping and highlighting are visual only. An incomplete fence is never copied. Control characters such as ESC, NUL, stray CR and directional overrides are shown inertly and prevent copying that selection. Only successful clipboard process completion shows **Copied**. No code is sent to the pane, a shell, a tmux buffer or OSC 52.

## Diagnose and reverse

Run `varanda reader status` in a Varanda shell, or `varanda reader status %3` from a second terminal for a specific live pane. Find pane numbers with `tmux -L varanda list-panes -a -F '#{pane_id} #{@label}'`. Status omits content, paths and session IDs. If it reports waiting, run `varanda extra-deps` to see which hook events are missing, then check all three hooks, the CLI environment, startup trust and the chosen launch command. An interrupted turn can remain pending until the next prompt. When unavailable, manually use [Codex /copy](https://learn.chatgpt.com/docs/developer-commands) or [Claude /copy](https://code.claude.com/docs/en/commands).

These operations affect **all opted-in runs in this runtime directory** and leave agents running.

- `varanda reader blocks` drops full messages and restricts future responses to code only. The next prompt starts collection again.
- `varanda reader off` or `varanda snippets clear` deletes runtime records and revokes the current runs. Launching through Varanda again is a new opt-in.
- For permanent removal, revoke first, remove only the command entries you added to the provider settings, then run the normal CLI commands. Existing agent sessions can finish without interruption. Clear the system clipboard separately if needed.
