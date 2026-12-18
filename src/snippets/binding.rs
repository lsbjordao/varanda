use crate::{pane_id, valid, SOCKET};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    process::Command,
};

pub type Check<T> = Result<T, &'static str>;
pub const INVALID: &str = "Cannot verify this Varanda pane. Try /copy.";
pub fn owner(m: &fs::Metadata) -> bool {
    m.uid() == unsafe { libc::geteuid() }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Process {
    pub(crate) pid: u32,
    start: u64,
}
impl Process {
    pub(crate) fn read(pid: u32) -> Option<(Self, u32)> {
        let path = format!("/proc/{pid}/stat");
        if !owner(&fs::metadata(&path).ok()?) {
            return None;
        }
        let stat = fs::read(path).ok()?;
        let fields = std::str::from_utf8(stat.rsplit(|&b| b == b')').next()?)
            .ok()?
            .split_ascii_whitespace()
            .collect::<Vec<_>>();
        if matches!(*fields.first()?, "Z" | "X") {
            return None;
        }
        Some((
            Self {
                pid,
                start: fields.get(19)?.parse().ok()?,
            },
            fields.get(1)?.parse().ok()?,
        ))
    }
    pub fn current() -> Check<Self> {
        Self::read(std::process::id()).map(|v| v.0).ok_or(INVALID)
    }
    pub fn live(self) -> bool {
        Self::read(self.pid).is_some_and(|p| p.0 == self)
    }
    pub fn under(self, root: Self) -> bool {
        let mut pid = self.pid;
        for i in 0..64 {
            let Some((process, parent)) = Self::read(pid) else {
                return false;
            };
            if i == 0 && process != self {
                return false;
            }
            if process == root {
                return true;
            }
            pid = parent;
        }
        false
    }
}

// Never start a server on a stale hook. The timeout applies only to queries,
// not display-popup, whose tmux client waits for the viewer to exit.
pub fn query(args: &[&str]) -> Check<String> {
    let out = Command::new("timeout")
        .args([
            "-k",
            "0.1",
            "0.4",
            "tmux",
            "-N",
            "-L",
            SOCKET,
            "-f",
            "/dev/null",
        ])
        .args(args)
        .output()
        .map_err(|_| INVALID)?;
    if !out.status.success() {
        return Err(INVALID);
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(|_| INVALID)?
        .trim_end_matches('\n')
        .into())
}
pub struct Pane {
    pub uid: String,
    pub key: String,
    pub root: Process,
    pub label: String,
    pub id: String,
    socket: String,
    server: Process,
}
impl Pane {
    pub fn resolve(p: &str) -> Check<Self> {
        if !pane_id(p) || p.len() > 12 {
            return Err(INVALID);
        }
        let row = query(&[
            "display-message",
            "-p",
            "-t",
            p,
            "#{pid}\t#{pane_id}\t#{pane_pid}\t#{@uid}\t#{@label}\t#{socket_path}",
        ])?;
        let fields: Vec<_> = row.split('\t').collect();
        let [pid, id, root, uid, label, path] = fields.as_slice() else {
            return Err(INVALID);
        };
        if *id != p || !valid(uid) || !valid(label) {
            return Err(INVALID);
        }
        let socket = fs::symlink_metadata(path).map_err(|_| INVALID)?;
        if !owner(&socket)
            || !socket.file_type().is_socket()
            || std::path::Path::new(path).file_name() != Some(SOCKET.as_ref())
        {
            return Err(INVALID);
        }
        let process = |s: &str| {
            s.parse()
                .ok()
                .and_then(Process::read)
                .map(|v| v.0)
                .ok_or(INVALID)
        };
        let server = process(pid)?;
        let root = process(root)?;
        let key = format!(
            "{}-{}-{}-{}-{}-{}",
            server.pid,
            server.start,
            socket.ino(),
            &p[1..],
            root.pid,
            root.start
        );
        Ok(Self {
            key,
            uid: uid.to_string(),
            root,
            label: label.to_string(),
            id: p.into(),
            socket: path.to_string(),
            server,
        })
    }
    pub fn here() -> Check<Self> {
        let tmux = env::var("TMUX").map_err(|_| INVALID)?;
        let mut parts = tmux.rsplitn(3, ',');
        parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(INVALID)?;
        let pid = parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(INVALID)?;
        let path = parts.next().ok_or(INVALID)?;
        if !path.ends_with(&format!("/{SOCKET}")) {
            return Err(INVALID);
        }
        let pane = Self::resolve(&env::var("TMUX_PANE").map_err(|_| INVALID)?)?;
        if pane.socket != path || pane.server.pid != pid || !Process::current()?.under(pane.root) {
            return Err(INVALID);
        }
        Ok(pane)
    }
    pub fn mark(&self, mode: &str) -> Check<()> {
        query(&["set-option", "-p", "-t", &self.id, "@varanda_reader", mode]).map(|_| ())
    }
}

pub fn client(pid: &str) -> Check<(Process, String)> {
    let process = pid.parse().ok().and_then(Process::read).ok_or(INVALID)?.0;
    let clients = query(&["list-clients", "-F", "#{client_pid} #{client_tty}"])?;
    let tty = clients
        .lines()
        .filter_map(|s| s.split_once(' '))
        .find(|(id, _)| *id == pid)
        .ok_or(INVALID)?
        .1;
    if !tty.starts_with("/dev/") || tty.chars().any(char::is_control) {
        return Err(INVALID);
    }
    Ok((process, tty.into()))
}
