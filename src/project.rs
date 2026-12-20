//! Project actions follow the selected pane, even when it is running an agent.
use crate::{cmd, deps::find, Result};
use std::{
    os::unix::process::CommandExt,
    path::{absolute, Path, PathBuf},
    process::{Command, Stdio},
};

// Prefer the desktop's configured terminal. Each launcher takes an argument
// vector, so neither the executable nor the project path needs shell quoting.
pub fn terminal() -> Option<(PathBuf, &'static [&'static str])> {
    const LAUNCHERS: &[(&str, &[&str])] = &[
        ("xdg-terminal-exec", &["--"]),
        ("x-terminal-emulator", &["-e"]),
        ("cosmic-term", &["-e"]),
        ("gnome-terminal", &["--window", "--"]),
        ("ptyxis", &["--new-window", "--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["--window", "--execute"]),
        ("kitty", &[]),
        ("alacritty", &["-e"]),
        ("foot", &[]),
        ("xterm", &["-e"]),
    ];
    LAUNCHERS
        .iter()
        .find_map(|&(name, args)| find(name).map(|path| (path, args)))
}

pub fn open_git(pane: &str) -> Result<()> {
    let dir = cmd(&["display-message", "-p", "-t", pane, "#{pane_current_path}"])?;
    if !Path::new(&dir).is_absolute() {
        return Err("Cannot read this terminal's working directory.".into());
    }
    let repo = Command::new("git")
        .args(["-C", &dir, "rev-parse", "--show-toplevel"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .map_err(|e| format!("Cannot run Git. Check that git is on PATH.\n{e}"))?;
    if !repo.status.success() {
        return Err(format!(
            "Cannot open a Git working tree from {dir}.\n{}",
            String::from_utf8_lossy(&repo.stderr).trim_end()
        ));
    }
    let root = String::from_utf8(repo.stdout).map_err(|_| "Invalid UTF-8 in repository path.")?;
    let root = root.strip_suffix('\n').unwrap_or(&root);
    let gitui = find("gitui").ok_or("Install GitUI and make sure gitui is on PATH.")?;
    let (launcher, args) = terminal().ok_or(
        "No supported terminal found for GitUI. Install a terminal or configure xdg-terminal-exec.",
    )?;

    // Some launchers ignore the inherited directory. Give GitUI the root
    // explicitly too, and keep the window independent of the tmux job.
    Command::new(absolute(&launcher).map_err(crate::err)?)
        .args(args)
        .arg(absolute(gitui).map_err(crate::err)?)
        .args(["-d", root])
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", launcher.display()))?;
    Ok(())
}
