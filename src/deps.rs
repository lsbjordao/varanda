//! `varanda extra-deps`: report which system programs Varanda calls and
//! which are missing. Read-only: it never installs, edits or runs `sudo`.
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const EVENTS: [&str; 3] = ["SessionStart", "UserPromptSubmit", "Stop"];
const MANAGERS: [(&str, &str); 4] = [
    ("apt-get", "sudo apt install"),
    ("dnf", "sudo dnf install"),
    ("pacman", "sudo pacman -S --needed"),
    ("zypper", "sudo zypper install"),
];

/// Package that provides a tool, per manager in `MANAGERS` order.
fn package(tool: &str, manager: usize) -> &'static str {
    let names: [&str; 4] = match tool {
        "tmux" => ["tmux"; 4],
        "zenity" => ["zenity"; 4],
        "bash" => ["bash"; 4],
        "git" => ["git"; 4],
        "timeout" => ["coreutils"; 4],
        "paplay" => [
            "pulseaudio-utils",
            "pulseaudio-utils",
            "libpulse",
            "pulseaudio-utils",
        ],
        "pw-play" => [
            "pipewire-bin",
            "pipewire-utils",
            "pipewire",
            "pipewire-tools",
        ],
        "aplay" => ["alsa-utils"; 4],
        "wl-copy" => ["wl-clipboard"; 4],
        "xclip" => ["xclip"; 4],
        "xdg-open" => ["xdg-utils"; 4],
        _ => return "",
    };
    names[manager]
}

fn executable(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Same lookup `Command::new` performs for a bare name. Without PATH, libc
/// falls back to its default search path, so do the same.
pub(crate) fn find(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| executable(p))
}

/// `tmux -V` prints e.g. "tmux 3.4", "tmux 3.3a" or "tmux next-3.5".
fn tmux_version(out: &str) -> Option<(u32, u32)> {
    let v = out.split_whitespace().nth(1)?.trim_start_matches("next-");
    let (major, minor) = v.split_once('.').unwrap_or((v, "0"));
    let minor: String = minor.chars().take_while(char::is_ascii_digit).collect();
    Some((major.parse().ok()?, minor.parse().unwrap_or(0)))
}

/// Hook events among `EVENTS` that lack a `snippets ingest <provider>` command.
fn missing_hooks(settings: &serde_json::Value, provider: &str) -> Vec<&'static str> {
    let needle = format!("snippets ingest {provider}");
    EVENTS
        .into_iter()
        .filter(|event| {
            let groups = settings["hooks"][event].as_array();
            !groups.into_iter().flatten().any(|group| {
                let hooks = group["hooks"].as_array();
                hooks
                    .into_iter()
                    .flatten()
                    .any(|h| h["command"].as_str().is_some_and(|c| c.contains(&needle)))
            })
        })
        .collect()
}

fn set(name: &str) -> bool {
    env::var_os(name).is_some_and(|s| !s.is_empty())
}

fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").unwrap_or_default())
}

/// `$var`, else `$HOME/default`. `None` without either: an empty HOME would
/// silently check the current directory's project settings instead.
fn config_dir(var: &str, default: &str) -> Option<PathBuf> {
    match env::var_os(var).filter(|v| !v.is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None if set("HOME") => Some(home().join(default)),
        None => None,
    }
}

/// Codex also accepts hooks inline in `config.toml`. Commented lines do not count.
fn toml_has(path: &Path, needle: &str) -> bool {
    fs::read_to_string(path).is_ok_and(|s| {
        s.lines()
            .any(|l| !l.trim_start().starts_with('#') && l.contains(needle))
    })
}

fn shown(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(rest) if !home().as_os_str().is_empty() => format!("~/{}", rest.display()),
        _ => p.display().to_string(),
    }
}

/// Hook status for one agent CLI: Claude reads `settings.json`, Codex reads
/// `hooks.json` or inline hooks in `config.toml`.
fn hook_status(provider: &str) -> (&'static str, String) {
    let (var, default, name) = if provider == "claude" {
        ("CLAUDE_CONFIG_DIR", ".claude", "settings.json")
    } else {
        ("CODEX_HOME", ".codex", "hooks.json")
    };
    let Some(dir) = config_dir(var, default) else {
        return ("skip", format!("HOME and {var} unset; hooks not checked"));
    };
    let file = dir.join(name);
    let needle = format!("snippets ingest {provider}");
    match fs::read_to_string(&file) {
        Err(_) if provider == "codex" && toml_has(&dir.join("config.toml"), &needle) => (
            "ok",
            format!(
                "found in {} (events not checked)",
                shown(&dir.join("config.toml"))
            ),
        ),
        Err(_) => (
            "missing",
            format!("no {}; see docs/reader.md", shown(&file)),
        ),
        Ok(text) => match serde_json::from_str::<serde_json::Value>(&text) {
            Err(_) => ("warn", format!("{} is not valid JSON", shown(&file))),
            Ok(json) => match missing_hooks(&json, provider).as_slice() {
                [] => ("ok", format!("{} has all three hooks", shown(&file))),
                events => (
                    "missing",
                    format!(
                        "{} lacks {}; see docs/reader.md",
                        shown(&file),
                        events.join(", ")
                    ),
                ),
            },
        },
    }
}

struct Report {
    required_missing: bool,
    suggest: Vec<&'static str>,
}

impl Report {
    fn line(&self, status: &str, name: &str, note: &str) {
        println!("  {status:<8} {name:<14} {note}");
    }
    /// Report one tool. Returns whether it was found.
    fn tool(&mut self, name: &'static str, purpose: &str, required: bool) -> bool {
        let found = find(name);
        match &found {
            Some(p) => self.line("ok", name, &format!("{purpose} ({})", p.display())),
            None => {
                self.line(if required { "MISSING" } else { "missing" }, name, purpose);
                self.required_missing |= required;
                if required {
                    self.suggest.push(name);
                }
            }
        }
        found.is_some()
    }
}

pub fn run(args: &[String]) -> crate::Result<()> {
    if !args.is_empty() {
        return Err("Usage: varanda extra-deps".into());
    }
    let mut r = Report {
        required_missing: false,
        suggest: Vec::new(),
    };
    let wayland = set("WAYLAND_DISPLAY");
    let x11 = set("DISPLAY");
    let session = match (wayland, x11) {
        (true, true) => "Wayland with XWayland",
        (true, false) => "Wayland",
        (false, true) => "X11",
        _ => "none detected",
    };
    println!(
        "Varanda {} — external programs\n",
        env!("CARGO_PKG_VERSION")
    );
    println!("Varanda never installs these. Display session: {session}.\n");

    println!("Required (workspaces, panes, toolbar, dialogs)");
    if r.tool("tmux", "panes, sessions and toolbar", true) {
        let out = Command::new("tmux").arg("-V").output();
        let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        match text.as_deref().ok().and_then(tmux_version) {
            Some(v) if v >= (3, 6) => {}
            // Distributions may not ship 3.6 yet, so suggest no package.
            Some((a, b)) if (a, b) >= (3, 4) => r.line(
                "missing",
                "pane padding",
                &format!("needs tmux ≥ 3.6; found {a}.{b}"),
            ),
            Some((a, b)) => {
                r.line(
                    "MISSING",
                    "tmux ≥ 3.4",
                    &format!("found {a}.{b}; upgrade tmux"),
                );
                r.required_missing = true;
                r.suggest.push("tmux");
            }
            None => r.line("warn", "tmux version", "could not read `tmux -V`"),
        }
    }
    r.tool("zenity", "workspace, folder and confirmation dialogs", true);
    r.tool("bash", "shell in every Varanda terminal", true);
    r.line("ok", "GTK 3", "attachment tray; linked into this build");
    if !wayland && !x11 {
        r.line(
            "warn",
            "display",
            "no WAYLAND_DISPLAY or DISPLAY; dialogs and tray need one",
        );
    }

    // The preference lives under HOME, which `chime::enabled` requires.
    let chime = match set("HOME") {
        false => "unknown",
        true if crate::chime::enabled() => "on",
        true => "off",
    };
    println!("\nAgent question chime (optional, currently {chime})");
    let timeout = r.tool(
        "timeout",
        "bounds tmux queries and playback (coreutils)",
        false,
    );
    if !timeout {
        r.suggest.push("timeout");
    }
    let players = ["paplay", "pw-play", "aplay"]
        .map(|p| r.tool(p, "audio player, tried in this order", false));
    if !players.contains(&true) {
        r.line("warn", "chime", "no audio player: the chime stays silent");
        r.suggest.push("paplay");
    } else if !timeout {
        r.line(
            "warn",
            "chime",
            "players start through timeout: the chime stays silent",
        );
    }
    println!("  {:<8} {:<14} run `varanda chime test` to hear it", "", "");

    println!("\nAttachments (built in)");
    r.line(
        "ok",
        "clipboard",
        "GTK reads images on Wayland and X11; no extra tool",
    );

    println!("\nReader and Snippets (optional)");
    let wl = wayland && r.tool("wl-copy", "copy text on Wayland (wl-clipboard)", false);
    let xc = x11 && r.tool("xclip", "copy text on X11 and XWayland", false);
    if !wayland && !x11 {
        r.line("warn", "copy", "no display session: copying is unavailable");
    } else if !wl && !xc {
        r.line(
            "warn",
            "copy",
            "no clipboard tool: Copy fails; the agent's /copy still works",
        );
        r.suggest.push(if wayland { "wl-copy" } else { "xclip" });
    }
    if !r.tool("xdg-open", "open links in the browser (xdg-utils)", false) {
        r.suggest.push("xdg-open");
    }
    if !timeout {
        r.line(
            "warn",
            "timeout",
            "missing: Reader and Snippets cannot query panes",
        );
    }
    for cli in ["claude", "codex"] {
        if find(cli).is_none() {
            r.line("skip", cli, "CLI not on PATH; hooks not checked");
            continue;
        }
        let (status, note) = hook_status(cli);
        r.line(status, &format!("{cli} hooks"), &note);
    }

    println!("\nAccess Git (optional)");
    if !r.tool("git", "find the active terminal's repository", false) {
        r.suggest.push("git");
    }
    let tuis = crate::project::installed_tuis();
    if tuis.is_empty() {
        r.line("missing", "Git TUI", "install gitui, lazygit or tig");
    }
    for (tui, path) in &tuis {
        r.line(
            "ok",
            tui.command,
            &format!("{} ({})", tui.name, path.display()),
        );
    }
    let terminal = crate::project::terminal();
    if let Some((path, _)) = &terminal {
        r.line("ok", "terminal", &path.display().to_string());
    } else {
        r.line(
            "missing",
            "terminal",
            "configure xdg-terminal-exec or install a supported terminal",
        );
    }

    println!();
    if r.suggest.is_empty() {
        if !tuis.is_empty() && terminal.is_some() {
            println!("Nothing to install.");
        }
    } else if let Some(i) = MANAGERS.iter().position(|(m, _)| find(m).is_some()) {
        let mut pkgs = Vec::new();
        for tool in &r.suggest {
            if !pkgs.contains(&package(tool, i)) {
                pkgs.push(package(tool, i));
            }
        }
        println!(
            "To install what is missing, run:\n  {} {}",
            MANAGERS[i].1,
            pkgs.join(" ")
        );
    } else {
        println!(
            "Install with your package manager: {}",
            r.suggest.join(", ")
        );
    }
    if r.required_missing {
        return Err("Required programs are missing or too old.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tmux_versions() {
        assert_eq!(tmux_version("tmux 3.4\n"), Some((3, 4)));
        assert_eq!(tmux_version("tmux 3.3a"), Some((3, 3)));
        assert_eq!(tmux_version("tmux next-3.6"), Some((3, 6)));
        assert_eq!(tmux_version("tmux 4"), Some((4, 0)));
        assert_eq!(tmux_version("tmux master"), None);
        assert_eq!(tmux_version(""), None);
    }

    #[test]
    fn finds_missing_hook_events() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../docs/reader/claude.json")).unwrap();
        assert!(missing_hooks(&doc, "claude").is_empty());
        assert_eq!(missing_hooks(&doc, "codex"), EVENTS.to_vec());
        let partial = serde_json::json!({"hooks": {"Stop": [{"hooks": [
            {"type": "command", "command": "varanda snippets ingest claude"}
        ]}]}});
        assert_eq!(
            missing_hooks(&partial, "claude"),
            ["SessionStart", "UserPromptSubmit"]
        );
        assert_eq!(
            missing_hooks(&serde_json::json!({}), "claude"),
            EVENTS.to_vec()
        );
    }

    #[test]
    fn maps_every_tool_to_a_package() {
        for tool in [
            "tmux", "zenity", "bash", "timeout", "paplay", "pw-play", "aplay", "wl-copy", "xclip",
            "xdg-open", "git",
        ] {
            for i in 0..MANAGERS.len() {
                assert!(!package(tool, i).is_empty(), "{tool}");
            }
        }
    }
}
