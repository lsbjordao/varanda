use super::{binding::Check, extract::unsafe_char};
use std::{
    env,
    io::{ErrorKind, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
const ERROR: &str = "Copy failed. Check clipboard connection.";
pub fn copy(text: &str) -> Check<()> {
    if text.replace("\r\n", "\n").chars().any(unsafe_char) {
        return Err("Copy blocked: unsafe controls.");
    }
    let set = |name| env::var_os(name).is_some_and(|s| !s.is_empty());
    // Prefer the native Wayland tool. XWayland sessions also set DISPLAY,
    // so xclip still works there when wl-clipboard is not installed.
    let mut tools = Vec::new();
    if set("WAYLAND_DISPLAY") {
        tools.push(Command::new("wl-copy"));
    }
    if set("DISPLAY") {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard"]);
        tools.push(c);
    }
    if tools.is_empty() {
        return Err("No clipboard display. Try /copy.");
    }
    let mut missing = "Install wl-copy or xclip.";
    let mut child = None;
    for mut cmd in tools {
        // wl-copy and xclip keep running to serve the clipboard. tmux kills
        // the popup's process group on close, so detach them into their own
        // session or the copied text vanishes with the popup.
        // SAFETY: setsid is async-signal-safe and touches no Rust state.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        match cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(c) => {
                child = Some(c);
                break;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => {
                missing = ERROR;
                break;
            }
        }
    }
    let mut child = child.ok_or(missing)?;
    let start = Instant::now();
    let result = (|| {
        let mut pipe = child.stdin.take().ok_or(ERROR)?;
        // SAFETY: this descriptor belongs to the private, live write end.
        if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } < 0 {
            return Err(ERROR);
        }
        let mut bytes = text.as_bytes();
        while start.elapsed() < Duration::from_secs(2) && !bytes.is_empty() {
            match pipe.write(bytes) {
                Ok(0) => return Err(ERROR),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2))
                }
                _ => return Err(ERROR),
            }
        }
        drop(pipe);
        while bytes.is_empty() && start.elapsed() < Duration::from_secs(2) {
            if let Some(status) = child.try_wait().map_err(|_| ERROR)? {
                return if status.success() { Ok(()) } else { Err(ERROR) };
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Err("Clipboard timed out.")
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

// Open an HTTP(S) link in the default browser. Only an explicit click or key
// gets here.
pub fn open(url: &str) -> Check<()> {
    if !(url.starts_with("https://") || url.starts_with("http://"))
        || url.chars().any(|c| c.is_whitespace() || unsafe_char(c))
    {
        return Err("Only HTTP(S) links can be opened.");
    }
    let mut child = launch(url.as_ref())?;
    // Reap it without blocking the viewer.
    std::thread::spawn(move || child.wait());
    Ok(())
}

// Hand a link or an absolute path to the desktop's default program. It runs
// detached, so closing the popup or window cannot kill it.
pub fn launch(target: &std::ffi::OsStr) -> Check<std::process::Child> {
    let mut cmd = Command::new("xdg-open");
    // SAFETY: setsid is async-signal-safe and touches no Rust state.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                "Install xdg-utils to open this."
            } else {
                "Could not start xdg-open."
            }
        })
}
