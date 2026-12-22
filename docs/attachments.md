# Varanda Attachments

Focus the pane containing your draft. Click **📎 Attach** next to **Menu +**, or press **Ctrl+B**, release both keys and press lowercase **a**. **📎 Attach** and the **F12** menu entry appear only while Codex or Claude runs in the active pane. The menu lists the shortcut next to **Attach**, and the shortcut also opens Attach in other panes, such as Bash. Below 70 columns, it shows just **Attach**. F8 stays available to the application, and Ctrl+Shift+A may be handled by your terminal emulator.

The window uses GTK 3.24 on Linux. Install the build dependencies listed in the [README](../README.md#install), rebuild and use `varanda --reload` for an existing Varanda server. No agent wrapper, hook, API key, SDK or clipboard utility is required for Attach. The server must have access to the desktop display.

![Attachments tray with two pasted screenshots and a JSON file, ready to paste into a Claude Code prompt](images/attachments.png)

## Using a tray

1. Place the cursor in the original prompt. Open Attach and check the terminal name and detected application.
2. Choose several files, drop local files anywhere in the window, or use **Clipboard** or **Ctrl+V** for a PNG, JPEG or WebP. Repeat after each screenshot. The window only requests clipboard data on these actions. Varanda never takes ownership of the clipboard.
3. Check the thumbnails, dimensions, file sizes and total. Hover over a name for the absolute path. Use the arrows, **×** or **Clear tray**. Closing with Escape keeps pending items. Reopen the same terminal to resume.
4. Choose **Paste into terminal**. Review the result, continue typing and submit yourself. Only the application can confirm how it interpreted the paths.

The original files stay in place. Selecting the same absolute path twice keeps one entry. Captures are independent even if their bytes match. Image previews are decoded on a background thread with a 256 MiB allocation limit. An unavailable preview leaves the file reference usable. Originals and saved clipboard payloads retain their bytes. The preview alone is scaled.

## Delivery and limits

| Choice | Input to the program |
| --- | --- |
| Auto · Individual paths | One bracketed paste request per path. PNG, JPEG and WebP paths go individually to Codex or Claude. Other files include separator spaces. |
| Path list | A single space-separated, POSIX-quoted list. The program may interpret paths, including images, according to its own rules. |
| Shell escaped | One quoted list at a recognized Bash prompt, after confirmation. Use outside open quotes, substitutions and unfinished shell constructs. |

PDF, Markdown, text, CSV, JSON, YAML, XML, code, documents and spreadsheets are references. Access, file type support and agent limits depend on the consumer. No upload, conversion or automatic transfer to SSH, containers or cloud sessions occurs.

The default targets are local Codex, Claude Code and the pane's own Bash. An unverified pane can still accumulate items. For a trusted local text application, set `VARANDA_ATTACHMENT_PROGRAM` in the tmux server environment to its exact absolute executable path as shown by Linux `/proc/PID/exe`. This enables **Path list** with explicit confirmation at a noncanonical prompt starting with `> `, `>>> `, `❯ ` or `› `. Only opt in a program whose input behavior you understand. This setting applies to that executable across panes. It cannot override the checks for common remote commands, terminal modes or changed targets.

The current implementation checks the pane ID, server and pane process identities, terminal ID, session, foreground process group leader, executable, mount namespace, input flags, active pane, cursor area and prompt before delivering. It refuses copy mode, synchronized panes, disabled input, unknown processes, detected remote flags and incompatible prompts. If the foreground application changes, close and reopen Attach. A custom prompt, very long wrapped draft, wrapper, different CLI version or inaccessible Linux process metadata can prevent delivery. The prompt check is a heuristic. Avoid password fields, selection menus, active text selections and shell mode inside an agent. Keep the prompt focused during delivery. There is a small race between the last check and tmux writing to the PTY.

Paths must be absolute UTF-8 without control or bidirectional override characters. Individual image payloads over 1,000 characters are rejected. Varanda passes data to `tmux load-buffer` on stdin using a unique name. It uses `paste-buffer -p -d` with the original pane ID, without Enter or simulated submit keys. The [tmux manual](https://man.openbsd.org/tmux.1#paste-buffer) and [3.4 implementation](https://github.com/tmux/tmux/blob/3.4/cmd-paste-buffer.c) describe conditional bracketed paste. tmux 3.4 cannot attest that an image became an attachment. The process has no access to an application-level acknowledgment.

Each batch is checked before the first paste. Each successful event leaves the pending queue individually. If a later event fails, earlier successful paths stay out of the queue. An interrupted event is journaled. On reopening, compare the first indicated items against the prompt before choosing **Mark as pasted** or **Keep for retry**. A forced process kill can leave a temporary tmux buffer or an unrecorded cache file behind. Normal errors trigger buffer cleanup.

## Files, restoration and retention

The tray lives in `$XDG_CACHE_HOME/varanda/attachments/<terminal-id>/`, defaulting to `~/.cache/varanda/attachments/<terminal-id>/`. It contains a private JSON manifest and UUID-named captures. Directories are mode 0700, files 0600. An exclusive directory lock protects each tray. The cache must be outside Git repositories. Treat the paths and captures as sensitive. The cache is unencrypted and can be removed by system cache cleaners.

The key is the existing persistent terminal ID. A restored layout can recover pending files under that ID. It starts fresh shells and never replays input. Removing a workspace does not delete pending captures. Clear the tray before removing a workspace if you no longer need it.

Opening Attach checks for orphaned captures. Pending and unresolved entries are protected. Delivered captures remain protected while the originating pane process lives, even after detaching. The seven-day clock starts when cleanup first observes its exit, or when an unused capture is removed from the tray. Set `VARANDA_ATTACHMENT_RETENTION_DAYS` to a nonnegative integer in the server environment to adjust the interval. To reclaim eligible orphans immediately, close the trays and run the following.

```bash
varanda attachments clean
```

Cleanup skips locked trays and never deletes original references. Only retired capture names with matching owner, device, inode, private mode and a single regular-file link are eligible. Unrecognized files and symbolic links are left alone. A resumed agent in a new process may need a path after the retention period. Keep important images separately.

## Compatibility observations

Tested on Pop!_OS 24.04 LTS with tmux 3.4 and GTK 3.24.41. The experiments used disposable servers, synthetic images, an existing draft and no prompt submissions. CLI checks used temporary homes, dummy credentials and loopback endpoints. These results cover local composer behavior. They do not verify a model response, remote access or a resumed conversation containing prior submitted turns.

| Target | Observed result |
| --- | --- |
| Codex CLI 0.179.0 | Separate image markers in consecutive batches of 1, 3 and 10 PNGs. JPEG, WebP, Unicode, spaces, single and double quotes also produced markers. The GTK tray added two clipboard captures and ten more originals to the same draft. Text files appeared as paths. |
| Claude Code 2.1.353 | The same batches produced individual image markers. JPEG, WebP and quoted paths also worked. The GTK tray added two clipboard captures and ten originals to the draft. Text paths stayed visible. |
| GNU Bash 5.2.21 | Adjacent raw paths ran together. The confirmed, escaped list inserted distinct arguments with the draft intact. Disabled input and a closed target stopped delivery. |
| CPython 3.12.3 | Explicit manual mode inserted two paths as text at the interactive prompt. No code executed. |
| X11 via Xvfb | Toolbar click, Ctrl+B then a, Ctrl+V twice, close, reopen, GTK delivery, unchanged clipboard bytes and empty temporary buffer list passed. |
| Wayland via headless Cage | Two Ctrl+V captures and byte-identical clipboard after closing passed. Physical desktop integration and drag-and-drop across different file managers still need manual checks. |

No artificial interval was needed between separate tmux commands in the tested batches. Large files and different CLI versions may behave differently. The [Codex paste handler](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/bottom_pane/chat_composer/paste_input.rs), [composer](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/bottom_pane/chat_composer.rs) and [path parser](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/clipboard_paste.rs) informed the individual quoting strategy. [Claude Code's image workflow](https://code.claude.com/docs/en/common-workflows#work-with-images) describes its own supported inputs.

## Reproducing the tests

```bash
cargo test --locked
cargo build --locked
python3 tests/attachments.py target/debug/varanda
python3 tests/attachments.py target/debug/varanda --agents
bash tests/attachments_wayland.sh target/debug/varanda
```

X11 checks require Xvfb, xclip, xwininfo, libX11 and libXtst. The optional agents run needs both CLIs installed. Wayland checks need Cage, wtype, wl-clipboard and system Python with GdkPixbuf introspection. Both use private displays. The X11 test seeds original paths in a disposable manifest to avoid file-picker automation. For a manual check, drop files and choose several more, reorder and remove individual items, verify the full paths on hover, then switch panes and return.
