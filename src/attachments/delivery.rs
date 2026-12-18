use super::{
    binding::{query, Pane, Process},
    store::{checked, uuid, Session, Store},
    Result,
};
use crate::foreground::{foreground, App};
use std::{
    fs,
    io::Write,
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    process::Stdio,
};

const STOP: &str = "The destination changed or is not a local prompt. Focus it and reopen Attach.";
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Auto,
    List,
}
#[derive(PartialEq)]
pub struct Target {
    key: String,
    uid: String,
    pane: String,
    session: String,
    root: Process,
    foreground: Process,
    exe: std::path::PathBuf,
    pub app: App,
}

fn prompt(app: App, lines: &str) -> bool {
    let mut rows = lines.lines().rev();
    let Some(current) = rows.next() else {
        return false;
    };
    let lower = current.to_lowercase();
    if [
        "password",
        "passphrase",
        "senha:",
        "pin:",
        "verification code",
        "api key:",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return false;
    }
    if app == App::Bash {
        return current.ends_with('$')
            || current.contains("$ ")
            || current.ends_with('#')
            || current.contains("# ");
    }
    if app == App::Manual {
        return ["> ", ">>> ", "❯ ", "› "]
            .iter()
            .any(|prefix| current.starts_with(prefix) || current == prefix.trim_end());
    }
    let symbol = if app == App::Codex { '›' } else { '❯' };
    for row in std::iter::once(current).chain(rows) {
        if let Some(text) = row.strip_prefix(symbol) {
            let text = text.trim_start();
            if text.contains(" to confirm")
                || text.starts_with("Yes")
                || text.starts_with("No,")
                || text.as_bytes().get(1) == Some(&b'.') && text.as_bytes()[0].is_ascii_digit()
            {
                return false;
            }
            return !text.starts_with(['!', '/'])
                || text.starts_with("/tmp/")
                || text.starts_with("/home/");
        }
        if !row.is_empty() && !row.starts_with("  ") {
            break;
        }
    }
    false
}

impl Target {
    pub fn capture(pane: &Pane) -> Result<Self> {
        let p = &pane.id;
        let format = concat!(
            "#{pane_id} #{session_id} #{pane_tty} #{cursor_y} ",
            "#{pane_dead} #{pane_input_off} #{pane_in_mode} #{synchronize-panes} ",
            "#{pane_active} #{window_active}"
        );
        let row = query(&["display-message", "-p", "-t", p, format])?;
        let fields: Vec<_> = row.split_whitespace().collect();
        let [id, session, tty, y, "0", "0", "0", "0", "1", "1"] = fields.as_slice() else {
            return Err(STOP.into());
        };
        if *id != p || !tty.starts_with("/dev/pts/") {
            return Err(STOP.into());
        }
        let (foreground, exe, app) = foreground(pane.root)?;
        let term = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
            .open(tty)?;
        let mut attrs = std::mem::MaybeUninit::uninit();
        // SAFETY: tcgetattr initializes this termios on success. Opening the slave
        // with O_NOCTTY never changes the controlling terminal of this process.
        if unsafe { libc::tcgetattr(term.as_raw_fd(), attrs.as_mut_ptr()) } != 0 {
            return Err(STOP.into());
        }
        let flags = unsafe { attrs.assume_init() }.c_lflag;
        if flags & libc::ICANON != 0
            || (app != App::Manual && (flags & libc::ISIG != 0) != (app == App::Bash))
        {
            return Err(STOP.into());
        }
        // Inspect only the cursor area, in memory. Avoid copy/approval/password UIs.
        let start = y.parse::<usize>()?.saturating_sub(8).to_string();
        let lines = query(&["capture-pane", "-p", "-t", p, "-S", &start, "-E", y])?;
        if !prompt(app, &lines) {
            return Err(STOP.into());
        }
        Ok(Self {
            key: pane.key.clone(),
            uid: pane.uid.clone(),
            pane: p.clone(),
            session: session.to_string(),
            root: pane.root,
            foreground,
            exe,
            app,
        })
    }
    fn verify(&self) -> Result<()> {
        let pane = Pane::resolve(&self.pane).map_err(|_| STOP)?;
        if Self::capture(&pane).map_err(|_| STOP)? != *self {
            return Err(STOP.into());
        }
        Ok(())
    }
}

fn quote(s: &str) -> String {
    if s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_@%+=:,./-".contains(&b))
    {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

struct Buffer(String);
impl Buffer {
    fn load(text: &str) -> Result<Self> {
        if text.is_empty() || text.chars().any(char::is_control) {
            return Err("Unsafe paste.".into());
        }
        let b = Self(format!("varanda-attach-{}", uuid()?));
        let mut child = crate::tmux()
            .args(["-N", "load-buffer", "-b", &b.0, "-"])
            .stdin(Stdio::piped())
            .spawn()?;
        let written = child
            .stdin
            .take()
            .ok_or("No tmux input.")?
            .write_all(text.as_bytes());
        let status = child.wait()?;
        written?;
        if !status.success() {
            return Err("Could not load the temporary tmux buffer.".into());
        }
        Ok(b)
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        let _ = query(&["delete-buffer", "-b", &self.0]);
    }
}

pub trait AttachmentDelivery {
    fn deliver(&self, store: &mut Store, mode: Mode) -> Result<usize>;
}
pub struct BracketedPaste(pub Target);
impl AttachmentDelivery for BracketedPaste {
    fn deliver(&self, store: &mut Store, mode: Mode) -> Result<usize> {
        let target = &self.0;
        let count = store.paths().len();
        let individual = matches!(target.app, App::Claude | App::Codex) && mode != Mode::List;
        let mut payloads = vec![];
        for i in 0..count {
            let path = store.check_file(i)?;
            let value = quote(checked(&path)?);
            let image = path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "png" | "jpeg" | "jpg" | "webp"
                )
            });
            if individual && image {
                if value.chars().count() > 1000 {
                    return Err("Image path too long for an individual paste.".into());
                }
                payloads.push(value);
            } else if individual {
                payloads.push(format!(" {value} "));
            } else {
                payloads.push(value);
            }
        }
        if count == 0 {
            return Err("The tray is empty.".into());
        }
        if !individual {
            payloads = vec![format!(" {} ", payloads.join(" "))];
        }
        let n = if individual { 1 } else { count };
        let session = Session::new(target.root)?;
        target.verify()?;
        for value in payloads {
            for i in 0..n {
                store.check_file(i)?;
            }
            let buffer = Buffer::load(&value)?;
            store.begin(n, session.clone())?;
            if let Err(e) = target.verify() {
                store.resolve(false)?;
                return Err(e);
            }
            query(&[
                "paste-buffer",
                "-p",
                "-d",
                "-b",
                &buffer.0,
                "-t",
                &target.pane,
            ])
            .map_err(|_| "Paste outcome unknown. Check the prompt before retrying.")?;
            store.resolve(true)?;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quote_is_one_posix_word() {
        assert_eq!(quote("/tmp/abc.png"), "/tmp/abc.png");
        assert_eq!(
            quote("/café 新 d'água;$(id) \"#"),
            "'/café 新 d'\"'\"'água;$(id) \"#'"
        );
    }
    #[test]
    fn local_composer_only() {
        assert!(prompt(App::Codex, "› my draft\n  wrapped text"));
        assert!(prompt(App::Claude, "❯\u{a0}draft"));
        assert!(prompt(App::Bash, "bash-5.2$ echo "));
        for bad in [
            "Password:",
            "❯ !rm",
            "❯ /login",
            "❯ draft\nProceed?",
            "› draft\n  Password:",
        ] {
            for app in [App::Codex, App::Claude, App::Bash] {
                assert!(!prompt(app, bad));
            }
        }
    }
}
