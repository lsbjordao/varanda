mod attachments;
mod chime;
mod foreground;
mod snippets;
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
    cmd(&["set-environment", "-g", "VARANDA_BIN", bin])?;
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
    let t = format!("={n}:");
    let layout = cmd(&["display-message", "-p", "-t", &t, "#{window_layout}"])?;
    let rows = cmd(&[
        "list-panes",
        "-t",
        &t,
        "-F",
        "#{@uid}\t#{@label}\t#{pane_active}\t#{pane_current_command}\t#{pane_current_path}",
    ])?;
    let data = format!("{layout}\n{rows}\n");
    parse(&data)?;
    write_private(&file(n), &data)
}
fn parse(s: &str) -> Result<(&str, Vec<Vec<&str>>)> {
    let mut lines = s.lines();
    let layout = lines.next().ok_or("Missing layout")?;
    if layout.is_empty()
        || !layout
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b"x,{}[]".contains(&b))
    {
        return Err("Invalid layout".into());
    }
    let mut rows = vec![];
    for line in lines {
        let v: Vec<_> = line.split('\t').collect();
        if v.len() != 5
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
    let mut first = String::new();
    let mut active = String::new();
    for (i, v) in rows.iter().enumerate() {
        let p = spawn(
            n,
            if i == 0 { None } else { Some((&first, "-h")) },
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
            active = p
        }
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
    cmd(&[
        "swap-pane",
        "-s",
        p,
        "-t",
        &target,
        ";",
        "select-pane",
        "-t",
        p,
    ])?;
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
    let Some(_dialog_guard) = try_dialog_lock(&n)? else {
        return Ok(());
    };
    match mode {
        "rename" => return rename_terminal(&n, p),
        "swap" => return swap_terminal(&n, p),
        _ => {}
    }
    // Reader is optional. A missing client must not disable workspace controls.
    let origin = client.map(|id| snippets::Target::capture(p, id));
    // Offer only what this pane's opted-in run can show, as the toolbar does.
    let reader = cmd(&["display-message", "-p", "-t", p, "#{@varanda_reader}"]).unwrap_or_default();
    // F9 in bar.conf opens the first entry: name it here so it is found.
    let readers: &[&str] = match reader.as_str() {
        "Reader" => &["Reader (F9)", "Snippets"],
        "Snippets" => &["Snippets (F9)"],
        _ => &[],
    };
    let mut items = vec![
        "--list",
        "--title=Varanda · Terminals",
        "--height=550",
        "--width=410",
        "--column=Action",
        "--ok-label=Choose",
        "--cancel-label=Back",
        "New terminal on the right",
        "New terminal below",
    ];
    let sound = if chime::enabled() {
        "Mute agent questions"
    } else {
        "Sound for agent questions…"
    };
    items.extend(["Attach (F8)", sound]);
    items.extend(readers);
    items.extend([
        "Swap positions…",
        "Maximize or restore",
        "Arrange side by side",
        "Stack vertically",
        "Arrange in a grid",
        "Rename workspace",
        "Close terminal",
        "End workspace",
    ]);
    let Some(action) = dialog(&items)? else {
        return Ok(());
    };
    match action.as_str() {
        "Sound for agent questions…" => {
            if confirm("Play a short chime for questions and approval requests in all Varanda workspaces? Varanda checks the visible bottom lines of local Codex and Claude panes in memory. No text is saved.")? {
                chime::set(true)?;
                chime::play()?;
            }
            return Ok(());
        }
        "Mute agent questions" => return chime::set(false),
        "Attach (F8)" => {
            drop(_dialog_guard);
            return attachments::run(&["open".into(), p.into()]);
        }
        a if readers.contains(&a) => {
            drop(_dialog_guard);
            return origin
                .ok_or("Reload the toolbar to use Reader.")??
                .open(a.starts_with("Reader"));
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
        "Close terminal" => {
            if !confirm("Stop the process in this terminal? Closing the last terminal saves and ends the workspace.")?{return Ok(())}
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
                if c.len() == 5 && valid(c[1]) {
                    Some(format!(
                        "{} ({})",
                        c[1],
                        if valid(c[3]) { c[3] } else { "…" }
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
    if a.get(1).map(String::as_str) == Some("attachments") {
        return attachments::run(&a[2..]);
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
        println!("Varanda {}\n\nUsage: varanda [OPTION]\n       varanda reader|snippets launch codex|claude [args…]\n       varanda reader status|blocks|clear|off\n       varanda chime on|off|test|status    Agent question sound\n       varanda attachments clean    Delete orphaned captures\n       varanda clear    Delete Bash command history in this Varanda terminal\n\n  (no option)   Open the workspace picker\n  --init        Prepare local settings and print their directory\n  --reload      Reload the toolbar on the running Varanda server\n  -V, --version Show the version\n  -h, --help    Show this help",env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.get(1).map(String::as_str) == Some("clear") {
        eprintln!("Run varanda clear at a Varanda Bash prompt. In an older pane, run varanda --reload and then source ~/.config/varanda/clear.bash first.");
        std::process::exit(1);
    }
    init()?;
    if a.len() == 3 && matches!(a[1].as_str(), "menu" | "rename" | "swap" | "autosave") {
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
    fn names() {
        assert!(valid("Field-Notes"));
        for n in ["", "-a", "a.b", "a:b", "/tmp", "a b", "#S"] {
            assert!(!valid(n))
        }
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
        assert!(b.contains("range=user|reader"));
        assert!(b.contains("range=user|snippets"));
        assert!(b.contains("menu #{pane_id} #{client_pid}"));
        assert!(b.contains("range=user|rename"));
        assert!(b.contains("range=user|swap"));
        assert!(b.contains("MouseDrag1Border resize-pane -M"));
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
