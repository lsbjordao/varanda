//! Project actions follow the selected pane, even when it is running an agent.
use crate::{cmd, deps::find, Result};
use std::{
    ffi::OsStr,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::{absolute, Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub struct GitTui {
    pub name: &'static str,
    pub command: &'static str,
    path_flag: &'static str,
}

const GIT_TUIS: [GitTui; 3] = [
    GitTui {
        name: "GitUI",
        command: "gitui",
        path_flag: "-d",
    },
    GitTui {
        name: "Lazygit",
        command: "lazygit",
        path_flag: "--path",
    },
    GitTui {
        name: "Tig",
        command: "tig",
        path_flag: "-C",
    },
];

pub fn installed_tuis() -> Vec<(&'static GitTui, PathBuf)> {
    GIT_TUIS
        .iter()
        .filter_map(|tui| find(tui.command).map(|path| (tui, path)))
        .collect()
}

fn choose_tui() -> Result<Option<(&'static GitTui, PathBuf)>> {
    let mut installed = installed_tuis();
    match installed.len() {
        0 => return Err("Install GitUI, Lazygit or Tig and make sure it is on PATH.".into()),
        1 => return Ok(installed.pop()),
        _ => {}
    }
    let mut items = vec![
        "--list",
        "--title=Access Git",
        "--text=Choose a Git interface for this repository.",
        "--width=400",
        "--height=280",
        "--column=Git TUI",
        "--hide-header",
        "--ok-label=Open",
        "--cancel-label=Cancel",
    ];
    items.extend(installed.iter().map(|(tui, _)| tui.name));
    let Some(choice) = crate::dialog(&items)? else {
        return Ok(None);
    };
    Ok(installed.into_iter().find(|(tui, _)| tui.name == choice))
}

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

fn directory(pane: &str) -> Result<String> {
    let dir = cmd(&["display-message", "-p", "-t", pane, "#{pane_current_path}"])?;
    if !Path::new(&dir).is_absolute() {
        return Err("Cannot read this terminal's working directory.".into());
    }
    Ok(dir)
}

fn toplevel(dir: &str) -> std::io::Result<Output> {
    Command::new("git")
        .args(["-C", dir, "rev-parse", "--show-toplevel"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
}

/// The pane's repository root, or its own directory outside a working tree.
pub fn root(pane: &str) -> Result<PathBuf> {
    let dir = directory(pane)?;
    if let Ok(repo) = toplevel(&dir) {
        if repo.status.success() {
            let path = repo.stdout.strip_suffix(b"\n").unwrap_or(&repo.stdout);
            return Ok(PathBuf::from(OsStr::from_bytes(path)));
        }
    }
    Ok(dir.into())
}

pub fn open_git(pane: &str) -> Result<()> {
    let dir = directory(pane)?;
    let repo =
        toplevel(&dir).map_err(|e| format!("Cannot run Git. Check that git is on PATH.\n{e}"))?;
    if !repo.status.success() {
        return Err(format!(
            "Cannot open a Git working tree from {dir}.\n{}",
            String::from_utf8_lossy(&repo.stderr).trim_end()
        ));
    }
    let root = String::from_utf8(repo.stdout).map_err(|_| "Invalid UTF-8 in repository path.")?;
    let root = root.strip_suffix('\n').unwrap_or(&root);
    let Some((tui, executable)) = choose_tui()? else {
        return Ok(());
    };
    let (launcher, args) = terminal().ok_or(
        "No supported terminal found for Access Git. Install a terminal or configure xdg-terminal-exec.",
    )?;

    // Some launchers ignore the inherited directory. Give the TUI the root
    // explicitly too, and keep the window independent of the tmux job.
    Command::new(absolute(&launcher).map_err(crate::err)?)
        .args(args)
        .arg(absolute(executable).map_err(crate::err)?)
        .args([tui.path_flag, root])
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
