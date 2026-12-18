//! Conservative local foreground identification shared by Attach and the chime.
use crate::snippets::binding::Process;
use std::{fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const STOP: &str = "Cannot identify a local foreground application.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum App {
    Codex,
    Claude,
    Bash,
    Manual,
}
pub fn foreground(root: Process) -> Result<(Process, std::path::PathBuf, App)> {
    let stat = fs::read_to_string(format!("/proc/{}/stat", root.pid))?;
    let pid: u32 = stat
        .rsplit_once(')')
        .ok_or(STOP)?
        .1
        .split_ascii_whitespace()
        .nth(5)
        .ok_or(STOP)?
        .parse()?;
    let process = Process::read(pid).ok_or(STOP)?.0;
    if !process.under(root) {
        return Err(STOP.into());
    }
    let proc = std::path::PathBuf::from(format!("/proc/{pid}"));
    if fs::read_link(proc.join("ns/mnt"))? != fs::read_link("/proc/self/ns/mnt")?
        || fs::read_link(proc.join("root"))? != Path::new("/")
    {
        return Err(STOP.into());
    }
    let exe = fs::read_link(proc.join("exe"))?;
    let args = fs::read(proc.join("cmdline"))?;
    let mut argv = args
        .split(|&b| b == 0)
        .map(|s| std::str::from_utf8(s).unwrap_or(""));
    let first = argv.next().unwrap_or("");
    let name = Path::new(first)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let app = match exe.file_name().and_then(|s| s.to_str()) {
        Some("bash") if pid == root.pid => App::Bash,
        Some("codex") => App::Codex,
        Some("claude") => App::Claude,
        Some(_)
            if name == "claude" && exe.parent().is_some_and(|p| p.ends_with("claude/versions")) =>
        {
            App::Claude
        }
        Some("node" | "bun") => match argv.next().map(Path::new) {
            Some(p) if p.ends_with("@openai/codex/bin/codex.js") => App::Codex,
            Some(p) if p.ends_with("@anthropic-ai/claude-code/cli.js") => App::Claude,
            _ => return Err(STOP.into()),
        },
        // Manual path mode is opt-in for a specific local executable. Never
        // infer compatibility from a title or a prompt-looking glyph alone.
        Some(
            "ssh" | "mosh" | "telnet" | "docker" | "podman" | "kubectl" | "sudo" | "su" | "passwd"
            | "bash" | "zsh" | "fish" | "tmux" | "screen" | "login",
        ) => return Err(STOP.into()),
        Some(_)
            if std::env::var_os("VARANDA_ATTACHMENT_PROGRAM").is_some_and(|trusted| {
                Path::new(&trusted).is_absolute() && Path::new(&trusted) == exe
            }) =>
        {
            App::Manual
        }
        _ => return Err(STOP.into()),
    };
    if argv.any(|arg| {
        matches!(
            arg.split('=').next(),
            Some("--remote" | "--cloud" | "--teleport" | "--ssh" | "--env")
        )
    }) {
        return Err("Remote destinations cannot access local files.".into());
    }
    Ok((process, exe, app))
}
