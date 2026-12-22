mod attachments;
mod chime;
mod deps;
mod files;
mod foreground;
mod project;
mod snippets;
mod themes;
use std::env;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const SOCKET: &str = "varanda";
const BAR: &str = include_str!("bar.conf");
type Result<T> = std::result::Result<T, String>;

fn tmux() -> Command {
    let mut c = Command::new("tmux");
    c.args(["-L", SOCKET, "-f", "/dev/null"]);
    c
}

fn dialog(args: &[&str]) -> Result<Option<String>> {
    let out = Command::new("zenity")
        .args(args)
        .output()
        .map_err(|e| format!("Zenity unavailable: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8(out.stdout)
                .map_err(|_| "UTF-8 is required.")?
                .trim_end_matches('\n')
                .to_string(),
        )),
        Some(1) if out.stderr.is_empty() => Ok(None),
        Some(1) if !String::from_utf8_lossy(&out.stderr).contains("cannot open display") => {
            Ok(None)
        }
        _ => Err(String::from_utf8_lossy(&out.stderr).into_owned()),
    }
}

fn valid(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && !name.starts_with('-')
}

fn list() -> Result<String> {
    let out = tmux()
        .env("LC_ALL", "C")
        .args([
            "list-sessions",
            "-F",
            "#{session_name} #{session_windows} #{session_attached}",
        ])
        .output()
        .map_err(|e| format!("tmux unavailable: {e}"))?;
    let err = String::from_utf8_lossy(&out.stderr);
    if !out.status.success()
        && !err.contains("no server running")
        && !err.contains("No such file or directory")
        && !err.contains("no sessions")
    {
        return Err(err.into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn configure(exe: &Path) -> Result<()> {
    // Pass the path as data, never as tmux configuration or shell code.
    let bin = exe
        .to_str()
        .ok_or("The installation path must be valid UTF-8.")?;
    if !exe.is_file() {
        return Err("Varanda has moved. Reopen the launcher from its new location.".into());
    }
    // A picker may outlive a cargo install. Its embedded bar and its
    // /proc/self/exe path are stale, so let the replacement configure tmux.
    if env::current_exe().map_err(err)? != exe {
        let status = Command::new(exe).arg("--reload").status().map_err(err)?;
        return if status.success() {
            Ok(())
        } else {
            Err("The updated Varanda could not reload the toolbar.".into())
        };
    }
    cmd(&["set-environment", "-g", "VARANDA_BIN", bin])?;
    // Re-sourcing a tmux config leaves removed bindings behind. Only retire
    // the legacy Attach shortcuts when they still belong to Varanda.
    for key in ["F8", "C-S-a"] {
        if cmd(&["list-keys", "-T", "root", key]).is_ok_and(|line| {
            line.contains("$VARANDA_BIN") && line.contains("attachments open #{pane_id}")
        }) {
            cmd(&["unbind-key", "-nq", key])?;
        }
    }
    let mut child = tmux()
        .args(["source-file", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(BAR.as_bytes())
        .map_err(|e| e.to_string())?;
    if child.wait().map_err(|e| e.to_string())?.success() {
        // A saved theme replaces the defaults bar.conf just set.
        let _ = themes::restore();
        // A sound failure must never block the workspace picker.
        if chime::enabled() {
            let _ = chime::start();
        }
        Ok(())
    } else {
        Err("Could not load the toolbar. Check your tmux version.".into())
    }
}

use std::{
    fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
fn err(e: std::io::Error) -> String {
    e.to_string()
}
fn base() -> PathBuf {
    PathBuf::from(env::var_os("HOME").expect("HOME")).join(".config/varanda")
}
fn file(n: &str) -> PathBuf {
    base().join("workspaces").join(format!("{n}.workspace"))
}
fn write_private(p: &Path, s: &str) -> Result<()> {
    let tmp = p.with_extension(format!("tmp-{}", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(err)?;
    f.write_all(s.as_bytes()).map_err(err)?;
    fs::rename(tmp, p).map_err(err)
}
fn init() -> Result<()> {
    for d in [base(), base().join("workspaces"), base().join("history")] {
        fs::create_dir_all(&d).map_err(err)?;
        if fs::symlink_metadata(&d)
            .map_err(err)?
            .file_type()
            .is_symlink()
        {
            return Err("The settings directory must not be a symbolic link.".into());
        }
        fs::set_permissions(d, fs::Permissions::from_mode(0o700)).map_err(err)?;
    }
    write_private(&base().join("clear.bash"), include_str!("clear.bash"))?;
    write_private(&base().join("terminal.bash"), include_str!("terminal.bash"))
}
fn cmd(a: &[&str]) -> Result<String> {
    let o = tmux().args(a).output().map_err(err)?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(String::from_utf8(o.stdout)
        .map_err(|_| "Invalid UTF-8")?
        .trim_end_matches('\n')
        .into())
}
fn ask(title: &str, def: &str) -> Result<Option<String>> {
    let s = dialog(&[
        "--entry",
        "--title=Varanda",
        "--text",
        title,
        &format!("--entry-text={def}"),
    ])?;
    if let Some(n) = &s {
        if !valid(n) {
            return Err("Use 1–32 ASCII letters, digits, underscores or hyphens. Do not start with a hyphen.".into());
        }
    }
    Ok(s)
}
fn folder() -> Result<Option<String>> {
    let home = env::var("HOME").map_err(|_| "HOME")?;
    let start = if Path::new(&format!("{home}/Repos")).is_dir() {
        format!("{home}/Repos/")
    } else {
        format!("{home}/")
    };
    dialog(&[
        "--file-selection",
        "--directory",
        "--title=Choose a starting folder",
        &format!("--filename={start}"),
    ])
}
fn confirm(s: &str) -> Result<bool> {
    Ok(dialog(&[
        "--question",
        "--no-markup",
        "--title=Varanda",
        "--text",
        s,
        "--ok-label=Confirm",
        "--cancel-label=Cancel",
    ])?
    .is_some())
}
fn uid() -> String {
    format!(
        "{:x}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        std::process::id()
    )
}
fn path_ok(d: &str) -> bool {
    Path::new(d).is_absolute()
        && !d.chars().any(|c| c.is_control() || c == '#')
        && Path::new(d).is_dir()
}
fn spawn(n: &str, parent: Option<(&str, &str)>, id: &str, label: &str, d: &str) -> Result<String> {
    if !valid(n) || !valid(id) || !valid(label) || !path_ok(d) {
        return Err(format!(
            "Check the names and choose an existing folder without # or control characters. {d}"
        ));
    }
    let history = base().join("history").join(format!("{id}.history"));
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&history)
        .map_err(err)?;
    let hist = format!("HISTFILE={}", history.display());
    let rc = base().join("terminal.bash");
    let mut a = match parent {
        None => vec!["new-session", "-d", "-x", "180", "-y", "54", "-s", n],
        Some((p, dir)) => vec!["split-window", dir, "-t", p],
    };
    a.extend([
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        d,
        "/usr/bin/env",
        &hist,
        "/bin/bash",
        "--rcfile",
        rc.to_str().ok_or("HOME")?,
        "-i",
    ]);
    let p = cmd(&a)?;
    cmd(&["set-option", "-p", "-t", &p, "@uid", id])?;
    cmd(&["set-option", "-p", "-t", &p, "@label", label])?;
    Ok(p)
}
fn save(n: &str) -> Result<()> {
    if !valid(n) {
        return Err("Invalid name".into());
    }
    let t = main_window(n)?;
    let layout = cmd(&["display-message", "-p", "-t", &t, "#{window_layout}"])?;
    let rows = cmd(&[
        "list-panes",
        "-t",
        &t,
        "-F",
        "#{@uid}\t#{@label}\t#{pane_active}\t#{pane_current_command}\t#{pane_current_path}",
    ])?;
    // Minimized terminals follow, marked by a sixth field. A workspace
    // without them keeps the five-field format older versions read.
    let hidden = cmd(&[
        "list-panes",
        "-s",
        "-t",
        &format!("={n}"),
        "-F",
        "#{@varanda_hidden}\t#{@uid}\t#{@label}\t0\t#{pane_current_command}\t#{pane_current_path}\tmin",
    ])?;
    let mut data = format!("{layout}\n{rows}\n");
    for row in hidden.lines().filter_map(|l| l.strip_prefix("1\t")) {
        data.push_str(row);
        data.push('\n');
    }
    parse(&data)?;
    write_private(&file(n), &data)
}
fn parse(s: &str) -> Result<(&str, Vec<Vec<&str>>)> {
    let mut lines = s.lines();
    let layout = lines.next().ok_or("Missing layout")?;
    // tmux 3.8 may still return its JSON layout after a live layout change
    // (for example, swap-pane) until the server reloads the configuration.
    // Both forms are valid input to `select-layout`.
    let legacy = !layout.is_empty()
        && layout
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b"x,{}[]".contains(&b));
    let json = layout.starts_with('{') && layout.ends_with('}');
    if !(legacy || json) {
        return Err("Invalid layout".into());
    }
    let mut rows = vec![];
    for line in lines {
        let v: Vec<_> = line.split('\t').collect();
        if !(v.len() == 5 || v.len() == 6 && v[5] == "min")
            || !valid(v[0])
            || !valid(v[1])
            || !matches!(v[2], "0" | "1")
            || !path_ok(v[4])
        {
            return Err(
                "A terminal ID, name or directory is missing or invalid. Check the workspace file."
                    .into(),
            );
        }
        rows.push(v);
    }
    if rows.is_empty() {
        return Err("No terminals found".into());
    }
    Ok((layout, rows))
}
fn restore(n: &str) -> Result<()> {
    let s = fs::read_to_string(file(n)).map_err(err)?;
    let (layout, rows) = parse(&s)?;
    let (mut rows, mut hidden): (Vec<_>, Vec<_>) = rows.into_iter().partition(|v| v.len() == 5);
    // Keep one terminal on screen even if the file minimized them all.
    if rows.is_empty() {
        rows = std::mem::take(&mut hidden);
    }
    let mut first = String::new();
    // tmux inserts a split right after its target and fills the layout in
    // pane order, so each terminal must follow the previous one.
    let mut last = String::new();
    let mut active = String::new();
    for (i, v) in rows.iter().enumerate() {
        let p = spawn(
            n,
            if i == 0 { None } else { Some((&last, "-h")) },
            v[0],
            v[1],
            v[4],
        )?;
        attachments::restore_count(&p, v[0]);
        if i == 0 {
            first = p.clone()
        } else {
            cmd(&["select-layout", "-t", &first, "even-horizontal"])?;
        }
        if v[2] == "1" {
            active = p.clone()
        }
        last = p;
    }
    // Each minimized terminal starts beside the first and leaves at once,
    // so the saved layout still matches the visible panes.
    for v in &hidden {
        let p = spawn(n, Some((&first, "-h")), v[0], v[1], v[4])?;
        attachments::restore_count(&p, v[0]);
        hide(n, &p, v[1])?;
    }
    cmd(&["select-layout", "-t", &first, layout])?;
    if !active.is_empty() {
        cmd(&["select-pane", "-t", &active])?;
    }
    Ok(())
}
fn rename_terminal(n: &str, p: &str) -> Result<()> {
    let old = cmd(&["display-message", "-p", "-t", p, "#{@label}"])?;
    if let Some(label) = ask("Terminal name", &old)? {
        cmd(&["set-option", "-p", "-t", p, "@label", &label])?;
        save(n)?;
    }
    Ok(())
}
// Renames a workspace: the saved layout file and, when running, the tmux session.
// History files are keyed by terminal ID, so they are unaffected.
fn rename_workspace(old: &str, running: bool) -> Result<Option<String>> {
    let Some(new) = ask("New workspace name", old)? else {
        return Ok(None);
    };
    if new == old {
        return Ok(None);
    }
    if file(&new).exists() || live()?.contains(&new) {
        return Err("This workspace already exists.".into());
    }
    if running {
        cmd(&["rename-session", "-t", &format!("={old}"), &new])?;
        save(&new)?;
        let _ = fs::remove_file(file(old));
    } else {
        fs::rename(file(old), file(&new)).map_err(err)?;
    }
    Ok(Some(new))
}
fn pane_id(p: &str) -> bool {
    p.strip_prefix('%')
        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}
fn swap_terminal(n: &str, p: &str) -> Result<()> {
    let rows = cmd(&["list-panes", "-t", p, "-F", "#{pane_id} #{@label}"])?;
    let panes: Vec<_> = rows
        .lines()
        .filter_map(|r| r.split_once(' '))
        .filter(|(id, l)| pane_id(id) && valid(l))
        .collect();
    let (_, label) = panes
        .iter()
        .find(|(id, _)| *id == p)
        .ok_or("Terminal unavailable")?;
    if panes.len() < 2 {
        cmd(&[
            "display-message",
            "-t",
            p,
            "Open another terminal to swap positions.",
        ])?;
        return Ok(());
    }
    let title = format!("--text=Swap {label} with which terminal?");
    let mut args = vec![
        "--list",
        "--title=Varanda · Swap positions",
        &title,
        "--width=390",
        "--height=285",
        "--column=ID",
        "--column=Terminal",
        "--print-column=1",
        "--ok-label=Swap",
        "--cancel-label=Cancel",
    ];
    for &(id, name) in &panes {
        if id != p {
            args.extend([id, name]);
        }
    }
    let Some(target) = dialog(&args)? else {
        return Ok(());
    };
    if target == p || !panes.iter().any(|(id, _)| *id == target) {
        return Err("Invalid selection".into());
    }
    let current = cmd(&["list-panes", "-t", p, "-F", "#{pane_id} #{@label}"])?;
    if current != rows {
        return Err("The terminals have changed. Please select again.".into());
    }
    cmd(&["swap-pane", "-s", p, "-t", &target])?;
    cmd(&["select-pane", "-t", p])?;
    save(n)
}
// tmux starts a separate process for each click or F12 press. Keep the
// lock file in place: all processes must lock the same inode, even on exit.
fn try_dialog_lock(workspace: &str) -> Result<Option<fs::File>> {
    use std::os::unix::io::AsRawFd;
    extern "C" {
        fn flock(fd: std::os::raw::c_int, operation: std::os::raw::c_int) -> std::os::raw::c_int;
    }
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(base().join(format!(".dialog-{workspace}.lock")))
        .map_err(err)?;
    // SAFETY: the owned File keeps the descriptor valid throughout flock.
    // Linux releases the lock on close, including after an abnormal exit.
    if unsafe { flock(lock.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0 {
        return Ok(Some(lock));
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(err(error))
    }
}

/// tmux's tiled shape: rows and columns for `n` panes.
fn grid_shape(n: usize) -> (usize, usize) {
    let (mut rows, mut cols) = (1, 1);
    while rows * cols < n {
        rows += 1;
        if rows * cols < n {
            cols += 1;
        }
    }
    (rows, cols)
}
/// Splits `total` cells into `parts` sizes separated by one-cell borders.
fn spread(total: usize, parts: usize) -> Result<Vec<usize>> {
    let room = total.checked_sub(parts - 1).filter(|r| *r >= parts);
    let room = room.ok_or("The window is too small for this layout.")?;
    let mut v = vec![room / parts; parts];
    v[parts - 1] += room % parts;
    Ok(v)
}
fn layout_checksum(body: &str) -> String {
    let mut c: u16 = 0;
    for b in body.bytes() {
        c = (c >> 1) | ((c & 1) << 15);
        c = c.wrapping_add(b.into());
    }
    format!("{c:04x}")
}
/// Grid positions in the order tmux assigns panes to a column-first tree:
/// each entry is the pane's index in tiled reading order.
fn column_order(n: usize) -> Vec<Vec<usize>> {
    let (rows, cols) = grid_shape(n);
    (0..cols)
        .map(|c| (0..rows).map(|r| r * cols + c).filter(|&i| i < n).collect())
        .collect()
}
/// A tiled-shaped layout whose columns split independently. `ids` must be
/// in the window's pane order, which tmux follows when assigning cells.
fn column_grid(w: usize, h: usize, ids: &[&str]) -> Result<String> {
    let columns = column_order(ids.len());
    let widths = spread(w, columns.len())?;
    let (mut x, mut next, mut cells) = (0, 0, vec![]);
    for (col, cw) in columns.iter().zip(widths) {
        let mut y = 0;
        let mut leaves = vec![];
        for ch in spread(h, col.len())? {
            leaves.push(format!("{cw}x{ch},{x},{y},{}", ids[next]));
            next += 1;
            y += ch + 1;
        }
        cells.push(if leaves.len() == 1 {
            leaves.remove(0)
        } else {
            format!("{cw}x{h},{x},0[{}]", leaves.join(","))
        });
        x += cw + 1;
    }
    let body = if cells.len() == 1 {
        // A lone column already spans the window at 0,0.
        cells.remove(0)
    } else {
        format!("{w}x{h},0,0{{{}}}", cells.join(","))
    };
    Ok(format!("{},{body}", layout_checksum(&body)))
}
fn arrange_columns(p: &str) -> Result<()> {
    // window_layout can be JSON or a classic checksum string on tmux 3.8.
    let size = cmd(&[
        "display-message",
        "-p",
        "-t",
        p,
        "#{window_width}x#{window_height}",
    ])?;
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("Unexpected tmux layout.")?;
    let mut panes: Vec<String> = cmd(&["list-panes", "-t", p, "-F", "#{pane_id}"])?
        .lines()
        .map(str::to_owned)
        .collect();
    let want: Vec<String> = column_order(panes.len())
        .concat()
        .into_iter()
        .map(|i| panes[i].clone())
        .collect();
    // Validate dimensions before moving any terminals.
    let ids: Vec<&str> = want.iter().map(|s| &s[1..]).collect();
    let layout = column_grid(w, h, &ids)?;
    // Keep each terminal where the tiled grid puts it.
    for (k, id) in want.iter().enumerate() {
        if panes[k] != *id {
            cmd(&["swap-pane", "-d", "-s", id, "-t", &panes[k]])?;
            let j = panes.iter().position(|x| x == id).ok_or("Pane moved.")?;
            panes.swap(k, j);
        }
    }
    cmd(&["select-layout", "-t", p, &layout])?;
    Ok(())
}

/// A minimized terminal lives alone in a window marked with this option.
/// The workspace's one unmarked window is the one on screen.
const HIDDEN: &str = "@varanda_hidden";

/// The window on screen: the current one unless it is hidden, which happens
/// only for a moment. A window made with tmux's own keys is not minimized.
fn main_window(n: &str) -> Result<String> {
    let rows = cmd(&[
        "list-windows",
        "-t",
        &format!("={n}"),
        "-F",
        "#{window_active}\t#{@varanda_hidden}\t#{window_id}",
    ])?;
    let visible: Vec<(&str, &str)> = rows
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let (active, hidden, id) = (f.next()?, f.next()?, f.next()?);
            (hidden != "1").then_some((active, id))
        })
        .collect();
    visible
        .iter()
        .find(|(active, _)| *active == "1")
        .or(visible.first())
        .map(|(_, id)| id.to_string())
        .ok_or_else(|| "No terminal is on screen.".into())
}
/// Minimized terminals of workspace `n`, as (pane id, label).
fn minimized(n: &str) -> Result<Vec<(String, String)>> {
    let rows = cmd(&["list-panes", "-s", "-t", &format!("={n}"), "-F", "#{@varanda_hidden}\t#{pane_id}\t#{@label}"])?;
    Ok(rows
        .lines()
        .filter_map(|l| l.strip_prefix("1\t")?.split_once('\t'))
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect())
}
/// Move a pane off screen. Its process, ID and pane options stay. The
/// destination names the workspace: without it, tmux picks the most recently
/// used session. One tmux call marks the window, so no save sees it unmarked.
fn hide(n: &str, p: &str, label: &str) -> Result<()> {
    let dest = format!("={n}:");
    cmd(&["break-pane", "-d", "-s", p, "-t", &dest, "-n", label, ";", "set-option", "-w", "-t", p, HIDDEN, "1"])?;
    Ok(())
}
/// Minimizing relies on the reloaded toolbar: its hook brings a terminal
/// back when the window on screen closes, and it hides the window list.
fn can_minimize() -> bool {
    cmd(&["show-hooks", "-g", "session-window-changed"]).is_ok_and(|h| h.contains(" unhide "))
}
fn minimize(n: &str, p: &str) -> Result<()> {
    if cmd(&["display-message", "-p", "-t", p, "#{window_panes}"])? == "1" {
        return Err("Keep at least one terminal on screen.".into());
    }
    // Remember the full layout once, before the first terminal leaves.
    if minimized(n)?.is_empty() {
        let layout = cmd(&["display-message", "-p", "-t", p, "#{window_layout}"])?;
        let order = cmd(&["list-panes", "-t", p, "-F", "#{pane_id}"])?.replace('\n', " ");
        // Option commands resolve a pane target: "=n" alone matches nothing.
        cmd(&["set-option", "-t", &format!("={n}:"), "@varanda_layout", &layout])?;
        cmd(&["set-option", "-t", &format!("={n}:"), "@varanda_order", &order])?;
    }
    let label = cmd(&["display-message", "-p", "-t", p, "#{@label}"])?;
    hide(n, p, &label)
}
/// Bring minimized panes back beside `p`. The last one to return restores
/// the layout from before the first minimize if the same panes are present.
fn unminimize(n: &str, p: &str, ids: &[String]) -> Result<()> {
    for id in ids {
        let join = ["join-pane", "-h", "-s", id.as_str(), "-t", p];
        if cmd(&join).is_err() {
            // Too little room for another split: even out and retry once.
            cmd(&["select-layout", "-t", p, "tiled"])?;
            cmd(&join)?;
        }
    }
    if !minimized(n)?.is_empty() {
        return Ok(());
    }
    let s = format!("={n}:");
    let layout = cmd(&["show-options", "-qv", "-t", &s, "@varanda_layout"])?;
    let order = cmd(&["show-options", "-qv", "-t", &s, "@varanda_order"])?;
    cmd(&["set-option", "-u", "-t", &s, "@varanda_layout"])?;
    cmd(&["set-option", "-u", "-t", &s, "@varanda_order"])?;
    let order: Vec<&str> = order.split_whitespace().collect();
    let mut now: Vec<String> = cmd(&["list-panes", "-t", p, "-F", "#{pane_id}"])?
        .lines()
        .map(String::from)
        .collect();
    let mut sorted = now.clone();
    sorted.sort();
    let mut expected: Vec<String> = order.iter().map(|s| s.to_string()).collect();
    expected.sort();
    if layout.is_empty() || sorted != expected {
        return Ok(());
    }
    // tmux fills a layout in pane order: put each pane back in its slot.
    for k in 0..order.len() {
        if now[k] != order[k] {
            let j = now.iter().position(|id| id == order[k]).ok_or("Pane moved")?;
            cmd(&["swap-pane", "-d", "-s", order[k], "-t", &now[k]])?;
            now.swap(k, j);
        }
    }
    // A resized window can reject the old layout; the panes are back anyway.
    cmd(&["select-layout", "-t", p, &layout]).ok();
    Ok(())
}
/// The toolbar's "minimized" button and Menu +: one terminal or all of them.
fn restore_dialog(n: &str, p: &str) -> Result<()> {
    let hidden = minimized(n)?;
    if hidden.is_empty() {
        return Ok(());
    }
    let mut items = vec![
        "--list",
        "--title=Restore minimized terminals",
        "--text=Select a terminal to restore.",
        "--height=360",
        "--width=380",
        "--column=ID",
        "--column=Terminal",
        "--hide-column=1",
        "--print-column=1",
        "--hide-header",
        "--ok-label=Restore",
        "--cancel-label=Back",
        "all",
        "All terminals",
    ];
    for (id, label) in &hidden {
        items.extend([id.as_str(), label.as_str()]);
    }
    let Some(choice) = dialog(&items)? else {
        return Ok(());
    };
    let ids: Vec<String> = match choice.as_str() {
        "all" => hidden.into_iter().map(|(id, _)| id).collect(),
        id => hidden.into_iter().filter(|(h, _)| h == id).map(|(id, _)| id).collect(),
    };
    unminimize(n, p, &ids)?;
    save(n)
}
/// tmux shows another window when the one on screen closes, e.g. after its
/// last shell exits. A minimized terminal then becomes the visible one.
fn unhide_current(n: &str, p: &str) -> Result<()> {
    if cmd(&["display-message", "-p", "-t", p, "#{@varanda_hidden}"])? != "1" {
        return Ok(());
    }
    match main_window(n) {
        Ok(w) => {
            cmd(&["select-window", "-t", &w])?;
        }
        Err(_) => {
            cmd(&["set-option", "-w", "-u", "-t", p, HIDDEN])?;
            save(n)?;
        }
    }
    Ok(())
}

const ATTACH: &str = "Attach (Ctrl+B then a)";
const EXPLORER: &str = "Explorer (Ctrl+B then Shift+E)";
const ACCESS_GIT: &str = "Access Git (Ctrl+B then Shift+G)";
const CODEX: &str = "Start Codex with Reader";
const CLAUDE: &str = "Start Claude with Reader";

/// The verified local program in the pane's foreground, if any.
fn pane_app(p: &str) -> Option<foreground::App> {
    let pane = snippets::binding::Pane::resolve(p).ok()?;
    foreground::foreground(pane.root)
        .ok()
        .map(|(_, _, app)| app)
}
/// The pane's own Bash holds the foreground, so typed text reaches its prompt.
fn idle_shell(p: &str) -> bool {
    pane_app(p) == Some(foreground::App::Bash)
}

/// How to call this binary from a shell: `varanda` when PATH finds this
/// executable, otherwise its absolute path quoted for Bash.
fn self_command() -> Result<String> {
    let exe = env::current_exe().and_then(fs::canonicalize).map_err(err)?;
    let on_path = env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|d| fs::canonicalize(d.join("varanda")).is_ok_and(|f| f == exe))
    });
    if on_path {
        return Ok("varanda".into());
    }
    Ok(shell_quote(
        exe.to_str()
            .ok_or("The installation path must be valid UTF-8.")?,
    ))
}
fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b))
    {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn menu(p: &str, mode: &str, client: Option<&str>) -> Result<()> {
    if !pane_id(p) {
        return Err("Invalid terminal".into());
    }
    let n = cmd(&["display-message", "-p", "-t", p, "#{session_name}"])?;
    if !valid(&n) {
        return Err("Invalid workspace".into());
    }
    if mode == "autosave" {
        return save(&n);
    }
    if mode == "unhide" {
        return unhide_current(&n, p);
    }
    let Some(_dialog_guard) = try_dialog_lock(&n)? else {
        return Ok(());
    };
    match mode {
        "rename" => return rename_terminal(&n, p),
        "swap" => return swap_terminal(&n, p),
        "restore" => return restore_dialog(&n, p),
        "git" => return project::open_git(p),
        "files" => return files::open(p),
        _ => {}
    }
    // Reader is optional. A missing client must not disable workspace controls.
    let origin = client.map(|id| snippets::Target::capture(p, id));
    // Offer only what this pane's opted-in run can show.
    let mut reader = cmd(&["display-message", "-p", "-t", p, "#{@varanda_reader}"]).unwrap_or_default();
    // Typing into the pane is safe only at an idle Varanda prompt with no run.
    let app = pane_app(p);
    // `reader launch` execs the agent, so nothing clears the mark when it
    // exits. Back at the pane's own prompt the run is over: drop the stale
    // mark so F9 stops opening it and the menu offers a new launch.
    if !reader.is_empty() && app == Some(foreground::App::Bash) {
        let _ = cmd(&["set-option", "-p", "-t", p, "@varanda_reader", ""]);
        reader.clear();
    }
    // F9 in bar.conf opens the first entry: name it here so it is found.
    let readers: &[&str] = match reader.as_str() {
        "Reader" => &["Reader (F9)", "Snippets"],
        "Snippets" => &["Snippets (F9)"],
        _ => &[],
    };
    // Attach serves agent drafts. Ctrl+B then a still opens it anywhere.
    let attach: &[&str] = match app {
        Some(foreground::App::Codex | foreground::App::Claude | foreground::App::Manual) => {
            &[ATTACH]
        }
        _ => &[],
    };
    let starters: &[&str] = if readers.is_empty() && app == Some(foreground::App::Bash) {
        &[CODEX, CLAUDE]
    } else {
        &[]
    };
    let sound = if chime::enabled() {
        "Mute agent questions"
    } else {
        "Sound for agent questions…"
    };
    let hidden = minimized(&n).unwrap_or_default();
    let restore = format!("Restore minimized ({})…", hidden.len());
    let mut workspace = vec![
        "Arrange side by side",
        "Stack vertically",
        "Arrange in a grid",
        "Arrange in a grid by columns",
    ];
    if !hidden.is_empty() {
        workspace.push(&restore);
    }
    workspace.extend(["Themes…", "Rename workspace", "End workspace"]);
    let several = cmd(&["display-message", "-p", "-t", p, "#{window_panes}"])? != "1";
    let mut terminal = vec!["New terminal on the right", "New terminal below"];
    terminal.extend(attach);
    terminal.extend(readers);
    terminal.extend(starters);
    terminal.extend([sound, "Swap positions…", "Maximize or restore"]);
    if several && can_minimize() {
        terminal.push("Minimize terminal");
    }
    terminal.push("Close terminal");
    let title = format!("--title=Varanda · {n}");
    let mut items = vec![
        "--list",
        &title,
        "--height=600",
        "--width=470",
        // Zenity has no separators: the first column labels each section
        // once and only the action column is printed. Without headers the
        // rows cannot be re-sorted out of their sections.
        "--column=Section",
        "--column=Action",
        "--print-column=2",
        "--hide-header",
        "--ok-label=Choose",
        "--cancel-label=Back",
    ];
    for (section, actions) in [
        ("Workspace", &workspace[..]),
        ("Terminal", &terminal[..]),
        ("Project", &[EXPLORER, ACCESS_GIT][..]),
    ] {
        for (i, action) in actions.iter().enumerate() {
            items.extend([if i == 0 { section } else { "" }, *action]);
        }
    }
    let Some(action) = dialog(&items)? else {
        return Ok(());
    };
    match action.as_str() {
        EXPLORER => return files::open(p),
        ACCESS_GIT => return project::open_git(p),
        "Sound for agent questions…" => {
            if confirm("Play a short chime for questions and approval requests in all Varanda workspaces? Varanda checks the visible bottom lines of local Codex and Claude panes in memory. No text is saved.")? {
                chime::set(true)?;
                chime::play()?;
            }
            return Ok(());
        }
        "Mute agent questions" => return chime::set(false),
        ATTACH if !attach.is_empty() => {
            drop(_dialog_guard);
            return attachments::run(&["open".into(), p.into()]);
        }
        a if readers.contains(&a) => {
            drop(_dialog_guard);
            return origin
                .ok_or("Reload the toolbar to use Reader.")??
                .open(a.starts_with("Reader"));
        }
        a if starters.contains(&a) => {
            // The launch must run in the pane's own shell: binding checks
            // process ancestry. Recheck, since an agent may have started.
            if !idle_shell(p) {
                return Err("Start the agent at an idle Varanda prompt.".into());
            }
            let cli = if a == CODEX { "codex" } else { "claude" };
            cmd(&[
                "send-keys",
                "-t",
                p,
                "-l",
                &format!("{} reader launch {cli}", self_command()?),
            ])?;
            cmd(&["send-keys", "-t", p, "Enter"])?;
            return Ok(());
        }
        "New terminal on the right" | "New terminal below" => {
            let Some(d) = folder()? else { return Ok(()) };
            let Some(l) = ask("Terminal name", "Shell")? else {
                return Ok(());
            };
            spawn(
                &n,
                Some((
                    p,
                    if action == "New terminal on the right" {
                        "-h"
                    } else {
                        "-v"
                    },
                )),
                &uid(),
                &l,
                &d,
            )?;
        }
        "Swap positions…" => return swap_terminal(&n, p),
        "Rename workspace" => {
            rename_workspace(&n, true)?;
            return Ok(());
        }
        "Maximize or restore" => {
            cmd(&["resize-pane", "-Z", "-t", p])?;
        }
        "Arrange side by side" => {
            cmd(&["select-layout", "-t", p, "even-horizontal"])?;
        }
        "Stack vertically" => {
            cmd(&["select-layout", "-t", p, "even-vertical"])?;
        }
        "Arrange in a grid" => {
            cmd(&["select-layout", "-t", p, "tiled"])?;
        }
        "Arrange in a grid by columns" => arrange_columns(p)?,
        "Minimize terminal" => minimize(&n, p)?,
        "Themes…" => {
            drop(_dialog_guard);
            return themes::open(p, client);
        }
        a if a == restore && !hidden.is_empty() => {
            drop(_dialog_guard);
            return restore_dialog(&n, p);
        }
        "Close terminal" => {
            let question = if hidden.is_empty() {
                "Stop the process in this terminal? Closing the last terminal saves and ends the workspace."
            } else {
                "Stop the process in this terminal? Minimized terminals return to the screen if this is the last one shown."
            };
            if !confirm(question)? {
                return Ok(());
            }
            // Minimized terminals return first, so closing the last one on
            // screen never leaves a workspace with nothing visible.
            if !hidden.is_empty()
                && cmd(&["display-message", "-p", "-t", p, "#{window_panes}"])? == "1"
            {
                let ids: Vec<String> = hidden.iter().map(|(id, _)| id.clone()).collect();
                unminimize(&n, p, &ids)?;
            }
            save(&n)?;
            let last = cmd(&["display-message", "-p", "-t", p, "#{window_panes}"])? == "1";
            cmd(&["kill-pane", "-t", p])?;
            if last {
                return Ok(());
            }
        }
        "End workspace" => {
            if confirm(&format!(
                "Stop all processes in {n}? The layout and command histories will be kept."
            ))? {
                save(&n)?;
                cmd(&["kill-session", "-t", &format!("={n}")])?;
            }
            return Ok(());
        }
        _ => return Ok(()),
    }
    save(&n)
}
fn names() -> Result<Vec<String>> {
    let mut v = vec![];
    for item in fs::read_dir(base().join("workspaces")).map_err(err)? {
        let f = item.map_err(err)?.file_name();
        if let Some(n) = f
            .to_str()
            .and_then(|s| s.strip_suffix(".workspace"))
            .filter(|s| valid(s))
        {
            v.push(n.to_owned())
        }
    }
    v.sort();
    Ok(v)
}
fn live() -> Result<Vec<String>> {
    Ok(list()?
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|s| valid(s))
        .map(str::to_string)
        .collect())
}
fn chooser(exe: &Path) -> Result<bool> {
    let running = live()?;
    let mut all = names()?;
    for n in &running {
        if !all.contains(n) {
            all.push(n.clone())
        }
    }
    let mut args = vec![
        "--list",
        "--title=Varanda",
        "--text=Workspaces · Terminals",
        "--width=620",
        "--height=380",
        "--column=Workspace",
        "--column=Status",
        "--column=Last saved terminals",
        "--ok-label=Open",
        "--cancel-label=Quit",
        "+ New workspace",
        "",
        "",
    ];
    let mut summaries = vec![];
    for n in &all {
        let s = fs::read_to_string(file(n)).unwrap_or_default();
        let parts: Vec<_> = s
            .lines()
            .skip(1)
            .filter_map(|l| {
                let c: Vec<_> = l.split('\t').collect();
                if (c.len() == 5 || c.len() == 6 && c[5] == "min") && valid(c[1]) {
                    Some(format!(
                        "{} ({}{})",
                        c[1],
                        if valid(c[3]) { c[3] } else { "…" },
                        if c.len() == 6 { ", minimized" } else { "" }
                    ))
                } else {
                    None
                }
            })
            .collect();
        summaries.push(parts.join(", "));
    }
    for (n, s) in all.iter().zip(&summaries) {
        args.extend([
            n.as_str(),
            if running.contains(n) {
                "Running"
            } else {
                "Saved"
            },
            s.as_str(),
        ]);
    }
    args.extend([
        "✎ Rename workspace",
        "",
        "",
        "− Remove saved workspace",
        "",
        "",
    ]);
    let Some(choice) = dialog(&args)? else {
        return Ok(false);
    };
    if choice.is_empty() {
        return Ok(true);
    }
    if choice == "✎ Rename workspace" {
        let mut sel = vec!["--list", "--title=Rename", "--column=Workspace"];
        sel.extend(all.iter().map(String::as_str));
        if sel.len() == 3 {
            return Err("There is no workspace to rename.".into());
        }
        sel.splice(2..2, ["--ok-label=Rename", "--cancel-label=Cancel"]);
        if let Some(old) = dialog(&sel)? {
            if all.contains(&old) {
                rename_workspace(&old, running.contains(&old))?;
            }
        }
        return Ok(true);
    }
    if choice == "− Remove saved workspace" {
        let mut del = vec!["--list", "--title=Remove", "--column=Stopped workspaces"];
        del.extend(
            all.iter()
                .filter(|n| !running.contains(n))
                .map(String::as_str),
        );
        if del.len() == 3 {
            return Err("End a workspace before removing its saved layout.".into());
        }
        del.splice(2..2, ["--ok-label=Remove", "--cancel-label=Cancel"]);
        if let Some(n) = dialog(&del)? {
            if valid(&n)
                && !live()?.contains(&n)
                && confirm(&format!(
                    "Remove the saved layout for {n}? Folders and command histories will be kept."
                ))?
            {
                fs::remove_file(file(&n)).map_err(err)?;
            }
        }
        return Ok(true);
    }
    let n = if choice == "+ New workspace" {
        let Some(n) = ask("Workspace name", "")? else {
            return Ok(true);
        };
        if all.contains(&n) {
            return Err("This workspace already exists.".into());
        }
        let Some(d) = folder()? else { return Ok(true) };
        let Some(l) = ask("First terminal name", "Shell")? else {
            return Ok(true);
        };
        spawn(&n, None, &uid(), &l, &d)?;
        save(&n)?;
        n
    } else {
        if !all.contains(&choice) {
            return Err("Invalid selection".into());
        }
        if !running.contains(&choice) {
            restore(&choice)?;
        }
        choice
    };
    configure(exe)?;
    let status = tmux()
        .args(["attach-session", "-t", &format!("={n}")])
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("Could not attach to the workspace.".into());
    }
    if live()?.contains(&n) {
        save(&n)?;
    }
    Ok(true)
}
fn run() -> Result<()> {
    let a: Vec<_> = env::args().collect();
    if a.get(1).map(String::as_str) == Some("chime") {
        if let Err(e) = chime::run(&a[2..]) {
            eprintln!("Varanda: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("extra-deps") {
        // Plain report, no Zenity dialog: Zenity may be what is missing.
        if let Err(e) = deps::run(&a[2..]) {
            eprintln!("Varanda: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if let Some(kind @ ("themes" | "borders")) = a.get(1).map(String::as_str) {
        let rest = &a[2..];
        let done = if env::var_os("HOME").is_none_or(|h| h.is_empty()) {
            Err("HOME is not set.".to_string())
        } else if kind == "themes" && rest.first().is_some_and(|a| a == "pick") && rest.len() <= 2 {
            themes::pick(rest.get(1).map(String::as_str))
        } else {
            themes::run(kind, rest)
        };
        if let Err(e) = done {
            eprintln!("Varanda: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("attachments") {
        return attachments::run(&a[2..]);
    }
    if a.len() == 3 && a[1] == "files-window" {
        return files::window(Path::new(&a[2]));
    }
    if matches!(a.get(1).map(String::as_str), Some("reader" | "snippets")) {
        if let Err(error) = snippets::run(&a[1..]) {
            eprintln!("Varanda: {error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if a.len() == 2 && matches!(a[1].as_str(), "--version" | "-V") {
        println!("varanda {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.len() == 2 && matches!(a[1].as_str(), "--help" | "-h") {
        println!("Varanda {}\n\nUsage: varanda [OPTION]\n       varanda reader|snippets launch codex|claude [args…]\n       varanda reader status|blocks|clear|off\n       varanda chime on|off|test|status    Agent question sound\n       varanda attachments clean    Delete orphaned captures\n       varanda clear    Delete Bash command history in this Varanda terminal\n       varanda extra-deps    Check the external programs Varanda uses\n       varanda themes list|status|THEME    Toolbar and divider colours\n       varanda borders [color] list|status|NAME    Divider style or colour\n\n  (no option)   Open the workspace picker\n  --init        Prepare local settings and print their directory\n  --reload      Reload the toolbar on the running Varanda server\n  -V, --version Show the version\n  -h, --help    Show this help",env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("clear") {
        eprintln!("Run varanda clear at a Varanda Bash prompt. In an older pane, run varanda --reload and then source ~/.config/varanda/clear.bash first.");
        std::process::exit(1);
    }
    init()?;
    if a.len() == 3
        && matches!(
            a[1].as_str(),
            "menu" | "rename" | "swap" | "autosave" | "restore" | "unhide" | "git" | "files"
        )
    {
        return menu(&a[2], &a[1], None);
    }
    if a.len() == 4 && a[1] == "menu" {
        return menu(&a[2], &a[1], Some(&a[3]));
    }
    if a.len() == 2 && a[1] == "--reload" {
        return configure(&env::current_exe().map_err(err)?);
    }
    if a.len() == 2 && a[1] == "--init" {
        println!("{}", base().display());
        return Ok(());
    }
    if env::var_os("TMUX").is_some() || env::var_os("ZELLIJ").is_some() {
        return Err("Start Varanda outside tmux and Zellij.".into());
    }
    // Linux appends " (deleted)" to /proc/self/exe after an in-place upgrade.
    // Keep the original installation path across detach and picker cycles.
    let exe = env::current_exe().map_err(err)?;
    while chooser(&exe)? {}
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Varanda: {e}");
        let _ = dialog(&["--error", "--no-markup", "--text", &e]);
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_launcher_path_for_bash() {
        assert_eq!(
            shell_quote("/usr/local/bin/varanda"),
            "/usr/local/bin/varanda"
        );
        assert_eq!(shell_quote("/home/a b/varanda"), "'/home/a b/varanda'");
        assert_eq!(shell_quote("/x/it's"), "'/x/it'\\''s'");
    }
    #[test]
    fn names() {
        assert!(valid("Field-Notes"));
        for n in ["", "-a", "a.b", "a:b", "/tmp", "a b", "#S"] {
            assert!(!valid(n))
        }
    }
    #[test]
    fn column_grid_matches_tmux() {
        // Checksum of a layout tmux itself produced.
        assert_eq!(
            layout_checksum("262x58,0,0[262x26,0,0{72x26,0,0,0,189x26,73,0,1},262x31,0,27{130x31,0,27,2,131x31,131,27,4}]"),
            "16d5"
        );
        assert_eq!(column_order(3), [vec![0, 2], vec![1]]);
        assert_eq!(column_order(4), [vec![0, 2], vec![1, 3]]);
        assert_eq!(column_order(5), [vec![0, 2, 4], vec![1, 3]]);
        assert_eq!(column_order(2), [vec![0, 1]]);
        let g = column_grid(81, 24, &["1", "2", "3", "4"]).unwrap();
        assert!(g.ends_with(",81x24,0,0{40x24,0,0[40x11,0,0,1,40x12,0,12,2],40x24,41,0[40x11,41,0,3,40x12,41,12,4]}"));
        assert_eq!(column_grid(80, 24, &["7"]).unwrap()[5..], *"80x24,0,0,7");
        assert!(column_grid(2, 24, &["1", "2", "3"]).is_err());
    }
    #[test]
    fn layout() {
        let (_, v) = parse("abcd,80x24,0,0,1\nabc\tICC\t1\tbash\t/\n").unwrap();
        assert_eq!(v[0][1], "ICC")
    }
    #[test]
    fn bad_data() {
        for s in [
            "",
            "x\n",
            "a\n../tmp\tICC\t1\tbash\t/",
            "x\na\ta\t0\tbash\trelative",
        ] {
            assert!(parse(s).is_err())
        }
    }
    #[test]
    fn pane_targets() {
        assert!(pane_id("%0") && pane_id("%123"));
        for bad in ["%", "0", "%1;", "%1 %2", "-t"] {
            assert!(!pane_id(bad));
        }
    }
    #[test]
    fn menu_binding() {
        let b = BAR;
        for binding in b.lines().filter(|line| line.contains("run-shell")) {
            assert!(binding.contains(r#"'"$VARANDA_BIN" "#));
        }
        assert!(b.contains("MouseDown1StatusRight run-shell"));
        assert!(b.contains("F12 run-shell"));
        assert!(b.contains("range=user|attach"));
        assert!(b.contains("bind-key -T prefix a run-shell"));
        assert!(b.contains(r#"bind-key -T prefix G run-shell -b '"$VARANDA_BIN" git #{pane_id}'"#));
        assert!(!b.contains("bind -n F8") && !b.contains("bind -n C-S-a"));
        assert!(!b.contains("range=user|reader") && !b.contains("range=user|snippets"));
        assert!(b.contains("menu #{pane_id} #{client_pid}"));
        assert!(b.contains("range=user|rename"));
        assert!(b.contains("range=user|swap"));
        assert!(b.contains("MouseDrag1Border resize-pane -M"));
        assert!(b.contains("set -gq new-layouts off"));
        for area in [
            "Border",
            "Pane",
            "Status",
            "StatusLeft",
            "StatusRight",
            "StatusDefault",
        ] {
            assert!(b.contains(&format!("MouseDragEnd1{area} run-shell")));
        }
    }
}
