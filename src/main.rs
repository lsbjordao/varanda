use std::env;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const SOCKET: &str = "varanda-v2";
const BAR: &str = include_str!("barra.conf");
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
        .map_err(|e| format!("Zenity indisponível: {e}"))?;
    match out.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8(out.stdout)
                .map_err(|_| "É preciso usar UTF-8")?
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
        .map_err(|e| format!("tmux indisponível: {e}"))?;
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

fn configure() -> Result<()> {
    let mut child = tmux()
        .args(["source-file", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(bar()?.as_bytes())
        .map_err(|e| e.to_string())?;
    if child.wait().map_err(|e| e.to_string())?.success() {
        Ok(())
    } else {
        Err("Falha ao configurar a barra. Verifique a versão do tmux.".into())
    }
}

use std::{
    fs,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
fn bar() -> Result<String> {
    let exe = env::current_exe().map_err(err)?;
    let bin = exe.to_str().ok_or("Caminho inválido")?;
    if !bin
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    {
        return Err("Instale em caminho simples, sem espaços.".into());
    }
    Ok(BAR.replace("VARANDA_BIN", bin))
}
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
            return Err("Pasta de configuração é um link".into());
        }
        fs::set_permissions(d, fs::Permissions::from_mode(0o700)).map_err(err)?;
    }
    write_private(&base().join("terminal.bash"), include_str!("terminal.bash"))
}
fn cmd(a: &[&str]) -> Result<String> {
    let o = tmux().args(a).output().map_err(err)?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).into_owned());
    }
    Ok(String::from_utf8(o.stdout)
        .map_err(|_| "UTF-8 inválido")?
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
            return Err("Use 1–32 letras ASCII, números, _ ou hífen, sem hífen inicial.".into());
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
        "--title=Pasta inicial do terminal",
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
        "--ok-label=Confirmar",
        "--cancel-label=Cancelar",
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
        return Err(format!("Revise nomes e pasta (existente, sem #): {d}"));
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
        return Err("Nome inválido".into());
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
    let layout = lines.next().ok_or("Sem layout")?;
    if layout.is_empty()
        || !layout
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b"x,{}[]".contains(&b))
    {
        return Err("Layout inválido".into());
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
                "Painel sem nome interno ou pasta indisponível. Verifique o arquivo do workspace."
                    .into(),
            );
        }
        rows.push(v);
    }
    if rows.is_empty() {
        return Err("Sem terminais".into());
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
    if let Some(label) = ask("Nome do terminal", &old)? {
        cmd(&["set-option", "-p", "-t", p, "@label", &label])?;
        save(n)?;
    }
    Ok(())
}
fn pane_id(p: &str) -> bool {
    p.strip_prefix('%').map_or(false, |v| {
        !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())
    })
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
        .ok_or("Terminal indisponível")?;
    if panes.len() < 2 {
        cmd(&[
            "display-message",
            "-t",
            p,
            "Abra outro terminal para trocar de posição.",
        ])?;
        return Ok(());
    }
    let title = format!("--text=Trocar {label} de posição com qual terminal?");
    let mut args = vec![
        "--list",
        "--title=Varanda · Trocar de posição",
        &title,
        "--width=390",
        "--height=285",
        "--column=ID",
        "--column=Terminal",
        "--print-column=1",
        "--ok-label=Trocar",
        "--cancel-label=Cancelar",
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
        return Err("Seleção inválida".into());
    }
    let current = cmd(&["list-panes", "-t", p, "-F", "#{pane_id} #{@label}"])?;
    if current != rows {
        return Err("Os terminais mudaram. Abra a seleção novamente.".into());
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
fn menu(p: &str, mode: &str) -> Result<()> {
    if !pane_id(p) {
        return Err("Terminal inválido".into());
    }
    let n = cmd(&["display-message", "-p", "-t", p, "#{session_name}"])?;
    if !valid(&n) {
        return Err("Workspace inválido".into());
    }
    match mode {
        "autosave" => return save(&n),
        "rename" => return rename_terminal(&n, p),
        "swap" => return swap_terminal(&n, p),
        _ => {}
    }
    let Some(action) = dialog(&[
        "--list",
        "--title=Varanda · Terminais",
        "--height=455",
        "--width=410",
        "--column=Ação",
        "--ok-label=Escolher",
        "--cancel-label=Voltar",
        "Novo terminal à direita",
        "Novo terminal abaixo",
        "Trocar de posição…",
        "Maximizar ou restaurar",
        "Organizar lado a lado",
        "Organizar um acima do outro",
        "Organizar em grade automática",
        "Fechar terminal",
        "Encerrar workspace",
    ])?
    else {
        return Ok(());
    };
    match action.as_str() {
        "Novo terminal à direita" | "Novo terminal abaixo" => {
            let Some(d) = folder()? else { return Ok(()) };
            let Some(l) = ask("Nome do terminal", "Shell")? else {
                return Ok(());
            };
            spawn(
                &n,
                Some((
                    p,
                    if action == "Novo terminal à direita" {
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
        "Renomear terminal" => return rename_terminal(&n, p),
        "Trocar de posição…" => return swap_terminal(&n, p),
        "Maximizar ou restaurar" => {
            cmd(&["resize-pane", "-Z", "-t", p])?;
        }
        "Organizar lado a lado" => {
            cmd(&["select-layout", "-t", p, "even-horizontal"])?;
        }
        "Organizar um acima do outro" => {
            cmd(&["select-layout", "-t", p, "even-vertical"])?;
        }
        "Organizar em grade automática" => {
            cmd(&["select-layout", "-t", p, "tiled"])?;
        }
        "Fechar terminal" => {
            if !confirm("Encerrar o processo deste terminal? Se for o último, o workspace será salvo e encerrado.")?{return Ok(())}
            save(&n)?;
            let last = cmd(&["display-message", "-p", "-t", p, "#{window_panes}"])? == "1";
            cmd(&["kill-pane", "-t", p])?;
            if last {
                return Ok(());
            }
        }
        "Encerrar workspace" => {
            if confirm(&format!("Encerrar todos os processos de {n}? A configuração e os históricos serão preservados."))?{
 save(&n)?;cmd(&["kill-session","-t",&format!("={n}")])?;}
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
fn chooser() -> Result<bool> {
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
        "--text=Workspaces · Terminais",
        "--width=620",
        "--height=380",
        "--column=Workspace",
        "--column=Estado",
        "--column=Último registro",
        "--ok-label=Abrir",
        "--cancel-label=Sair",
        "+ Novo workspace",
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
                "Ativo"
            } else {
                "Salvo"
            },
            s.as_str(),
        ]);
    }
    args.extend(["− Excluir configuração", "", ""]);
    let Some(choice) = dialog(&args)? else {
        return Ok(false);
    };
    if choice.is_empty() {
        return Ok(true);
    }
    if choice == "− Excluir configuração" {
        let mut del = vec![
            "--list",
            "--title=Excluir",
            "--column=Workspaces encerrados",
        ];
        del.extend(
            all.iter()
                .filter(|n| !running.contains(n))
                .map(String::as_str),
        );
        if del.len() == 3 {
            return Err("Encerre o workspace antes de excluir sua configuração.".into());
        }
        if let Some(n) = dialog(&del)? {
            if valid(&n)
                && !live()?.contains(&n)
                && confirm(&format!(
                    "Excluir a configuração de {n}? As pastas e históricos serão mantidos."
                ))?
            {
                fs::remove_file(file(&n)).map_err(err)?;
            }
        }
        return Ok(true);
    }
    let n = if choice == "+ Novo workspace" {
        let Some(n) = ask("Nome do workspace", "")? else {
            return Ok(true);
        };
        if all.contains(&n) {
            return Err("Workspace já existe".into());
        }
        let Some(d) = folder()? else { return Ok(true) };
        let Some(l) = ask("Nome do primeiro terminal", "Shell")? else {
            return Ok(true);
        };
        spawn(&n, None, &uid(), &l, &d)?;
        save(&n)?;
        n
    } else {
        if !all.contains(&choice) {
            return Err("Seleção inválida".into());
        }
        if !running.contains(&choice) {
            restore(&choice)?;
        }
        choice
    };
    configure()?;
    let status = tmux()
        .args(["attach-session", "-t", &format!("={n}")])
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("Erro ao conectar".into());
    }
    if live()?.contains(&n) {
        save(&n)?;
    }
    Ok(true)
}
fn run() -> Result<()> {
    init()?;
    let a: Vec<_> = env::args().collect();
    if a.len() == 3 && matches!(a[1].as_str(), "menu" | "rename" | "swap" | "autosave") {
        return menu(&a[2], &a[1]);
    }
    if a.len() == 2 && a[1] == "--reload" {
        return configure();
    }
    if a.len() == 2 && a[1] == "--init" {
        println!("{}", base().display());
        return Ok(());
    }
    if env::var_os("TMUX").is_some() || env::var_os("ZELLIJ").is_some() {
        return Err("Abra fora do tmux e do Zellij.".into());
    }
    while chooser()? {}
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
        assert!(valid("Lista-Vermelha-MG"));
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
        let b = bar().unwrap();
        assert!(b.contains("MouseDown1StatusRight run-shell"));
        assert!(b.contains("F12 run-shell"));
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
