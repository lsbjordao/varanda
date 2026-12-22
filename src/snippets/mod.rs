pub(crate) mod binding;
pub(crate) mod clipboard;
pub(crate) mod document;
pub(crate) mod extract;
mod highlight;
pub(crate) mod layout;
pub(crate) mod state;
mod store;
pub(crate) mod ui;
use binding::{Check, Pane, Process, INVALID};
use state::{Content, Provider, State, MAX_EVENT};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::process::CommandExt,
    process::Command,
    time::Instant,
};
use store::Store;

fn launch(provider: &str, full: bool, args: &[String]) -> Check<()> {
    let source = Provider::parse(provider).ok_or("Choose codex or claude.")?;
    let pane = Pane::here()?;
    let mut state = State::new(
        source,
        full,
        fs::read_to_string("/proc/sys/kernel/random/uuid")
            .map_err(|_| INVALID)?
            .trim()
            .into(),
        Process::current()?,
    );
    {
        let store = Store::open(true)?;
        store.clean(false)?;
        store.save(&pane, &mut state)?;
    }
    pane.mark(if full { "Reader" } else { "Snippets" })?;
    let mut cli = Command::new(provider);
    // Codex otherwise runs hooks in its shared background server, outside
    // this pane and without VARANDA_READER_RUN, so no response arrives.
    if source == Provider::Codex && !args.iter().any(|a| a == "--no-daemon") {
        cli.arg("--no-daemon");
    }
    let _ = cli
        .args(args)
        .env("VARANDA_READER_RUN", &state.generation)
        .exec();
    if let Ok(store) = Store::open(false) {
        let _ = store.remove(&pane);
    }
    let _ = pane.mark("");
    Err("Could not start the selected CLI.")
}

fn input() -> Check<serde_json::Value> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    let mut buf = [0; 16384];
    let mut stdin = io::stdin().lock();
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        let millis = 300i32.saturating_sub(start.elapsed().as_millis() as i32);
        // SAFETY: one initialized pollfd, stdin locked for this loop.
        if millis <= 0 || unsafe { libc::poll(&mut fd, 1, millis) } <= 0 {
            return Err("Hook input timed out.");
        }
        let n = stdin.read(&mut buf).map_err(|_| INVALID)?;
        if n == 0 {
            break;
        }
        if bytes.len() + n > MAX_EVENT {
            return Err("Hook event exceeds 4 MiB.");
        }
        bytes.extend_from_slice(&buf[..n]);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "Invalid hook input. Check integration or use /copy.")
}
fn ingest(name: &str) -> Check<()> {
    let generation = env::var("VARANDA_READER_RUN").map_err(|_| INVALID)?;
    let provider = Provider::parse(name).ok_or(INVALID)?;
    let event = input();
    let pane = Pane::here()?;
    let store = Store::open(false)?;
    let mut s = store.get(&pane)?;
    if generation != s.generation || s.provider != provider || !Process::current()?.under(s.agent) {
        return Err(INVALID);
    }
    let revision = s.revision;
    match event {
        Ok(e) => s.event(&e, store::now()),
        Err(reason) => s.notice(reason),
    }
    if revision != s.revision {
        store.save(&pane, &mut s)?;
    }
    store.clean(false)
}

pub struct Target {
    pane: Pane,
    pid: String,
    client: Process,
    tty: String,
}
impl Target {
    pub fn capture(p: &str, pid: &str) -> Check<Self> {
        let (client, tty) = binding::client(pid)?;
        Ok(Self {
            pane: Pane::resolve(p)?,
            client,
            pid: pid.into(),
            tty,
        })
    }
    pub fn open(self, full: bool) -> crate::Result<()> {
        let p = &self.pane.id;
        if !self.client.live()
            || binding::client(&self.pid)?.1 != self.tty
            || Pane::resolve(p)?.key != self.pane.key
        {
            return Err(INVALID.into());
        }
        // A desktop window leaves the source terminal and other clients free.
        // Keep the tmux interface for shells without a graphical display.
        if gtk::init().is_ok() {
            return ui::open(self.pane, full);
        }
        let mode = if full { "reader" } else { "snippets" };
        // tmux 3.4 accepts separate argv entries, avoiding a shell entirely.
        let exe = env::current_exe().map_err(|_| INVALID)?;
        let bin = exe.to_str().ok_or(INVALID)?;
        // Replace the click handler instead of keeping a second Varanda
        // process waiting on the popup.
        let _ = crate::tmux()
            .args([
                "display-popup",
                "-E",
                "-c",
                &self.tty,
                "-t",
                p,
                "-w",
                "85%",
                "-h",
                "80%",
                "-S",
                "fg=#87dec1",
                "-T",
                " Varanda ",
                "--",
                bin,
                mode,
                "view",
                p,
                &self.pane.key,
            ])
            .exec();
        Err("Could not run tmux.".into())
    }
}

fn status(pane: Check<Pane>) {
    match pane.and_then(|p| Store::open(false)?.get(&p)) {
        Ok(s) => {
            let mode = if s.full { "Reader" } else { "Snippets" };
            let message = match &s.current.content {
                Content::Message(m) => m.as_str(),
                Content::Markdown(_) => "Final response received",
                Content::Blocks(b) if b.is_empty() => "No code blocks in this response",
                Content::Blocks(_) => "Code available",
            };
            println!(
                "{} · {mode} · {}",
                s.provider.name(),
                document::safe(message)
            );
        }
        Err(reason) => println!("{reason}"),
    }
}

fn finish() -> Check<()> {
    let pane = Pane::here()?;
    let store = Store::open(false)?;
    if matches!(store.get(&pane), Err(store::ENDED | store::OFF)) {
        drop(store);
        pane.mark("")?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> crate::Result<()> {
    let full = args[0] == "reader";
    let a: Vec<_> = args[1..].iter().map(String::as_str).collect();
    match a.as_slice() {
        ["ingest", provider] => {
            let _ = ingest(provider);
        }
        ["launch", provider, ..] => launch(provider, full, &args[3..])?,
        ["open", p, pid] => Target::capture(p, pid)?.open(full)?,
        ["view", p, key] => ui::run(p, key, full)?,
        ["finish"] => {
            let _ = finish();
        }
        ["status"] => status(Pane::here()),
        ["status", id] => status(Pane::resolve(id)),
        ["blocks"] => {
            Store::open(false)?.downgrade()?;
            update_marks("Snippets");
        }
        ["clear"] | ["off"] => {
            match Store::open(false) {
                Ok(store) => store.clean(true)?,
                Err(store::OFF) => {}
                Err(e) => return Err(e.into()),
            }
            update_marks("");
        }
        _ => {
            return Err("Use reader or snippets with launch, status, blocks, clear or off.".into())
        }
    }
    Ok(())
}

fn update_marks(mode: &str) {
    if let Ok(panes) = binding::query(&["list-panes", "-a", "-F", "#{pane_id} #{@varanda_reader}"])
    {
        for line in panes.lines() {
            if let Some((id, "Reader" | "Snippets")) = line.split_once(' ') {
                if let Ok(p) = Pane::resolve(id) {
                    let _ = p.mark(mode);
                }
            }
        }
    }
}
