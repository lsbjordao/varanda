//! Project files in a desktop window, independent of tmux. It creates files
//! and folders on request, and writes a file only when the user saves it.
mod highlight;
mod history;
mod icons;
mod json;
mod json_view;
mod markdown;
mod ui;

use crate::{err, project, Result};
use gtk::{gio, prelude::*};
use similar::{DiffTag, TextDiff};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Seek, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

pub use ui::window;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
// GTK lays out whole lines, so one huge line can freeze the window.
const MAX_LINE: usize = 50_000;
const MAX_ENTRIES: usize = 5000;

/// Open the pane's project. The window is its own process, so it outlives
/// the menu, the tmux job and the workspace.
pub fn open(pane: &str) -> Result<()> {
    let root = project::root(pane)?;
    Command::new(std::env::current_exe().map_err(err)?)
        .arg("files-window")
        .arg(root)
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not open the Explorer window: {e}"))?;
    Ok(())
}

/// Identifies one version of a file or directory on disk.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Stamp([i64; 5], u64);

impl Stamp {
    fn new(m: &fs::Metadata) -> Self {
        let times = [m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()];
        Self(
            [times[0], times[1], times[2], times[3], m.ino() as i64],
            m.len(),
        )
    }
    /// The same file with the same contents, though perhaps renamed.
    fn same_text(&self, other: &Self) -> bool {
        // Renaming changes only the third and fourth: the status time.
        let text = |s: &Self| (s.0[0], s.0[1], s.0[4], s.1);
        text(self) == text(other)
    }
    fn of(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(|m| Self::new(&m))
    }
}

#[derive(PartialEq, Debug)]
enum Content {
    Text {
        text: String,
        latin1: bool,
        bom: bool,
    },
    Notice(String),
}

fn read(path: &Path) -> (Option<Stamp>, Content) {
    match load(path) {
        Ok((stamp, content)) => (Some(stamp), content),
        Err(e) => (
            Stamp::of(path),
            Content::Notice(format!("Cannot read this file.\n{e}")),
        ),
    }
}

fn load(path: &Path) -> std::io::Result<(Stamp, Content)> {
    // Opening a FIFO without a writer would block the window.
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    let stamp = Stamp::new(&meta);
    let notice = |s: &str| Ok((stamp, Content::Notice(s.into())));
    if !meta.is_file() {
        return notice("Not a regular file.");
    }
    let mut bytes = vec![];
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return notice("This file is larger than 5 MiB, so it is not shown.");
    }
    Ok((stamp, decode(bytes)))
}

fn decode(bytes: Vec<u8>) -> Content {
    let binary = || {
        Content::Notice("Binary file, so its contents are not shown.\nThe ↗ button opens it in its default program.".into())
    };
    if bytes.contains(&0) {
        return binary();
    }
    let (text, latin1) = match String::from_utf8(bytes) {
        Ok(text) => (text, false),
        Err(e) => {
            let bytes = e.into_bytes();
            if bytes
                .iter()
                .any(|b| *b < 32 && !matches!(b, b'\t' | b'\n' | b'\r' | 12 | 27))
            {
                return binary();
            }
            (bytes.into_iter().map(char::from).collect(), true)
        }
    };
    if text.split(['\n', '\r']).any(|l| l.len() > MAX_LINE) {
        return Content::Notice("This file has a line too long to display.".into());
    }
    let (text, bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest.into(), true),
        None => (text, false),
    };
    Content::Text { text, latin1, bom }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Entry {
    name: OsString,
    dir: bool,
}

/// Sorted entries, folders first, and how many were left out.
fn list(dir: &Path) -> std::io::Result<(Vec<Entry>, usize)> {
    let mut entries = vec![];
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        if name == ".git" {
            continue;
        }
        let dir = match item.file_type() {
            Ok(t) if t.is_symlink() => fs::metadata(item.path()).is_ok_and(|m| m.is_dir()),
            Ok(t) => t.is_dir(),
            Err(_) => false,
        };
        entries.push(Entry { name, dir });
    }
    entries.sort_by_cached_key(|e| {
        (
            !e.dir,
            e.name.to_string_lossy().to_lowercase(),
            e.name.clone(),
        )
    });
    let extra = entries.len().saturating_sub(MAX_ENTRIES);
    entries.truncate(MAX_ENTRIES);
    Ok((entries, extra))
}

/// Whole-line replacements that turn `old` into `new`: (start, end in `old`,
/// inserted text), in characters and in order. Leaving the other lines alone
/// keeps the cursor and scroll position when an agent edits an open file.
fn changes(old: &str, new: &str) -> Vec<(i32, i32, String)> {
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(200))
        .diff_lines(old, new);
    let mut starts = vec![0];
    for line in diff.old_slices() {
        starts.push(starts[starts.len() - 1] + line.chars().count() as i32);
    }
    diff.ops()
        .iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| {
            let lines = op.old_range();
            (
                starts[lines.start],
                starts[lines.end],
                diff.new_slices()[op.new_range()].concat(),
            )
        })
        .collect()
}

#[derive(PartialEq, Debug)]
enum Unsaved {
    /// The file is no longer the version that was opened.
    Changed,
    /// The save did not complete. The stamp is set if the file was touched, so a retry
    /// does not mistake that for a change by another program.
    Failed(String, Option<Stamp>),
}

/// Overwrite `old`, putting it back if the new contents do not fit.
fn replace<F: Write + Seek>(
    file: &mut F,
    old: &[u8],
    new: &[u8],
    resize: impl Fn(&F, u64) -> std::io::Result<()>,
) -> std::result::Result<(), String> {
    let mut put = |bytes: &[u8]| {
        file.rewind()?;
        file.write_all(bytes)?;
        file.flush()?;
        resize(file, bytes.len() as u64)
    };
    let Err(e) = put(new) else { return Ok(()) };
    match put(old) {
        Ok(()) => Err(format!("{e}\nThe file on disk was left as it was.")),
        Err(_) => Err(format!(
            "{e}\nThe file on disk is now INCOMPLETE. Save it again."
        )),
    }
}

/// Save in place, which keeps permissions, links and ownership. Unless forced,
/// refuses when the file differs from the `opened` version.
fn write(
    path: &Path,
    text: &str,
    opened: Option<Stamp>,
    force: bool,
) -> std::result::Result<Stamp, Unsaved> {
    let failed = |e: std::io::Error| Unsaved::Failed(e.to_string(), None);
    let mut options = fs::OpenOptions::new();
    options
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK);
    let mut file = match options.open(path) {
        Ok(file) => {
            let meta = file.metadata().map_err(failed)?;
            if !meta.is_file() {
                return Err(Unsaved::Failed("Not a regular file.".into(), None));
            }
            if !force && opened != Some(Stamp::new(&meta)) {
                return Err(Unsaved::Changed);
            }
            file
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if !force && opened.is_some() {
                return Err(Unsaved::Changed);
            }
            options.create_new(true).open(path).map_err(failed)?
        }
        Err(e) => return Err(failed(e)),
    };
    let mut old = vec![];
    file.read_to_end(&mut old).map_err(failed)?;
    let done = replace(&mut file, &old, text.as_bytes(), |f, n| f.set_len(n))
        .and_then(|()| file.sync_all().map_err(|e| e.to_string()));
    if let Err(reason) = done {
        let now = file.metadata().ok().map(|m| Stamp::new(&m));
        return Err(Unsaved::Failed(reason, now));
    }
    file.metadata().map(|m| Stamp::new(&m)).map_err(failed)
}

#[derive(PartialEq, Debug)]
enum Kept {
    /// This disk has no trash, so only a permanent deletion is possible.
    NoTrash,
    Failed(String),
}

/// Move to the desktop's trash, or delete for good when told to. A symbolic
/// link goes alone: what it points to stays.
fn remove(path: &Path, forever: bool) -> std::result::Result<(), Kept> {
    if !forever {
        return gio::File::for_path(path)
            .trash(gio::Cancellable::NONE)
            .map_err(|e| {
                if e.matches(gio::IOErrorEnum::NotSupported) {
                    Kept::NoTrash
                } else {
                    Kept::Failed(e.message().into())
                }
            });
    }
    let failed = |e: std::io::Error| Kept::Failed(e.to_string());
    if fs::symlink_metadata(path).map_err(failed)?.is_dir() {
        fs::remove_dir_all(path).map_err(failed)
    } else {
        fs::remove_file(path).map_err(failed)
    }
}

/// Where typed text moves `from`, as `mv` would inside the project: a new
/// path, or a folder when it ends in “/”.
fn destination(root: &Path, from: &Path, typed: &str) -> std::result::Result<PathBuf, String> {
    let typed = typed.trim();
    let relative = Path::new(typed);
    let plain = |c| matches!(c, std::path::Component::Normal(_));
    if typed.contains('\0') || !relative.components().all(plain) {
        return Err("Type a path inside the project, without “..”.".into());
    }
    // The dialog shows this mark for bytes that are not text.
    let odd = '\u{fffd}';
    if typed.contains(odd) && !from.to_str().is_some_and(|f| f.contains(odd)) {
        return Err("This name has characters that cannot be shown. Type a new one.".into());
    }
    let mut to = root.join(relative);
    if typed.is_empty() || typed.ends_with('/') {
        if typed.is_empty() {
            return Err("Type a name.".into());
        }
        to.push(from.file_name().unwrap_or_default());
    }
    let parent = to.parent().unwrap_or(root);
    let shown = parent.strip_prefix(root).unwrap_or(parent).display();
    if !parent.is_dir() {
        return Err(format!("There is no folder “{shown}”."));
    }
    let inside = fs::canonicalize(parent).is_ok_and(|p| p.starts_with(root));
    if !inside && from.parent() != Some(parent) {
        return Err(format!("“{shown}” leads outside the project."));
    }
    if to != from && to.starts_with(from) {
        return Err("A folder cannot move into itself.".into());
    }
    Ok(to)
}

/// The real folder behind `dir`, when a link leads out of the project.
fn outside(root: &Path, dir: &Path) -> Option<PathBuf> {
    fs::canonicalize(dir).ok().filter(|p| !p.starts_with(root))
}

/// Rename without ever replacing something that exists.
fn rename(from: &Path, to: &Path) -> std::result::Result<(), String> {
    use std::os::unix::ffi::OsStrExt;
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let taken = || format!("“{name}” already exists there.");
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (Ok(a), Ok(b)) = (c(from), c(to)) else {
        return Err("Type a name.".into());
    };
    // SAFETY: both strings are valid and end in NUL.
    let done = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if done == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EEXIST) => Err(taken()),
        // Some network file systems lack the atomic form.
        Some(libc::EINVAL | libc::ENOSYS) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(taken());
            }
            fs::rename(from, to).map_err(|e| e.to_string())
        }
        Some(libc::EXDEV) => Err("That folder is on another disk.".into()),
        _ => Err(e.to_string()),
    }
}

/// Make an empty file or a folder. Never touches anything that exists.
fn create(dir: &Path, name: &str, folder: bool) -> std::result::Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
        return Err("Type a name without “/”.".into());
    }
    let path = dir.join(name);
    let made = if folder {
        fs::create_dir(&path)
    } else {
        fs::File::create_new(&path).map(drop)
    };
    match made {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(format!("“{name}” already exists here."))
        }
        Err(e) => Err(format!("Cannot create “{name}”: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("varanda-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lists_folders_first_without_git() {
        let t = Temp::new("list");
        for d in [".git", "src", "Docs"] {
            fs::create_dir(t.0.join(d)).unwrap();
        }
        for f in ["b.rs", "A.md", ".env"] {
            fs::write(t.0.join(f), "").unwrap();
        }
        symlink("src", t.0.join("link")).unwrap();
        symlink("missing", t.0.join("broken")).unwrap();
        let (entries, extra) = list(&t.0).unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.name.to_str().unwrap()).collect();
        assert_eq!(
            names,
            ["Docs", "link", "src", ".env", "A.md", "b.rs", "broken"]
        );
        assert_eq!((entries.iter().filter(|e| e.dir).count(), extra), (3, 0));
    }

    #[test]
    fn decodes_text_and_rejects_the_rest() {
        let text = |b: &[u8]| match decode(b.to_vec()) {
            Content::Text { text, latin1, .. } => Some((text, latin1)),
            Content::Notice(_) => None,
        };
        assert_eq!(text("olá\n".as_bytes()), Some(("olá\n".into(), false)));
        assert_eq!(text(b"\xef\xbb\xbfa"), Some(("a".into(), false)));
        assert_eq!(text(b"ol\xe1"), Some(("olá".into(), true)));
        assert_eq!(text(b"\x89PNG\x01"), None);
        assert_eq!(text(b"a\0b"), None);
        assert_eq!(text(&vec![b'x'; MAX_LINE + 1]), None);
    }

    #[test]
    fn saves_in_place_only_over_the_opened_version() {
        use std::os::unix::fs::PermissionsExt;
        let t = Temp::new("write");
        let file = t.0.join("run.sh");
        fs::write(&file, "a long first version").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
        symlink("run.sh", t.0.join("link")).unwrap();
        let opened = Stamp::of(&file);
        let saved = write(&t.0.join("link"), "short", opened, false).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"short");
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o750);
        assert!(t.0.join("link").is_symlink());
        assert_eq!(Some(saved), Stamp::of(&file));
        // Another program wrote it after it was opened.
        assert_eq!(write(&file, "mine", opened, false), Err(Unsaved::Changed));
        assert_eq!(fs::read(&file).unwrap(), b"short");
        write(&file, "mine", opened, true).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"mine");
        let opened = Stamp::of(&file);
        fs::remove_file(&file).unwrap();
        assert_eq!(write(&file, "x", opened, false), Err(Unsaved::Changed));
        assert!(!file.exists());
        write(&file, "x", None, false).unwrap();
        assert!(matches!(
            write(&t.0, "x", None, true),
            Err(Unsaved::Failed(..))
        ));
    }

    #[test]
    fn a_full_disk_keeps_the_old_file() {
        // Room for a number of bytes, as on a full disk.
        struct Disk(std::io::Cursor<Vec<u8>>, u64);
        impl Write for Disk {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                let left = self.1.saturating_sub(self.0.position()) as usize;
                if left == 0 {
                    return Err(std::io::ErrorKind::StorageFull.into());
                }
                self.0.write(&b[..b.len().min(left)])
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl Seek for Disk {
            fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
                self.0.seek(to)
            }
        }
        for (room, new, ok) in [(10, "longer than ten", false), (20, "short", true)] {
            let mut disk = Disk(std::io::Cursor::new(b"original".to_vec()), room);
            let size = std::cell::Cell::new(0);
            let done = replace(&mut disk, b"original", new.as_bytes(), |_, n| {
                size.set(n as usize);
                Ok(())
            });
            assert_eq!(done.is_ok(), ok);
            let kept = &disk.0.get_ref()[..size.get()];
            assert_eq!(kept, if ok { new.as_bytes() } else { b"original" });
        }
    }

    #[test]
    fn deleting_a_link_keeps_its_target() {
        let t = Temp::new("remove");
        fs::create_dir(t.0.join("real")).unwrap();
        fs::write(t.0.join("real/kept"), "").unwrap();
        symlink("real", t.0.join("link")).unwrap();
        remove(&t.0.join("link"), true).unwrap();
        assert!(!t.0.join("link").is_symlink() && t.0.join("real/kept").exists());
        remove(&t.0.join("real"), true).unwrap();
        assert!(!t.0.join("real").exists());
        assert!(matches!(
            remove(&t.0.join("real"), true),
            Err(Kept::Failed(_))
        ));
    }

    #[test]
    fn moves_inside_the_project_without_replacing() {
        let t = Temp::new("move");
        let root = fs::canonicalize(&t.0).unwrap();
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join("a.txt"), "a").unwrap();
        fs::write(root.join("src/a.txt"), "other").unwrap();
        symlink("/tmp", root.join("out")).unwrap();
        let from = root.join("a.txt");
        let to = |typed: &str| destination(&root, &from, typed);
        assert_eq!(to("b.txt").unwrap(), root.join("b.txt"));
        assert_eq!(to("src/deep/").unwrap(), root.join("src/deep/a.txt"));
        for wrong in [
            "",
            "/",
            "/tmp/x",
            "../x",
            "src/../../x",
            "none/x",
            "out/x",
            "./",
        ] {
            assert!(to(wrong).is_err(), "{wrong:?}");
        }
        assert!(destination(&root, &root.join("src"), "src/deep/").is_err());
        assert_eq!(outside(&root, &root.join("src")), None);
        assert!(outside(&root, &root.join("out")).is_some());
        let odd =
            root.join(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"ol\xe1.txt"));
        assert!(destination(&root, &odd, "src/ol\u{fffd}.txt").is_err());
        assert_eq!(
            destination(&root, &odd, "src/").unwrap(),
            root.join("src").join(odd.file_name().unwrap())
        );
        assert!(rename(&from, &root.join("src/a.txt")).is_err());
        assert!(rename(&from, &root.join("out")).is_err());
        assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), b"other");
        rename(&from, &root.join("src/deep/b.txt")).unwrap();
        assert_eq!(fs::read(root.join("src/deep/b.txt")).unwrap(), b"a");
        rename(&root.join("out"), &root.join("link")).unwrap();
        assert!(root.join("link").is_symlink());
    }

    #[test]
    fn creates_without_overwriting() {
        let t = Temp::new("create");
        let file = create(&t.0, " notes.md ", false).unwrap();
        assert_eq!(file, t.0.join("notes.md"));
        fs::write(&file, "kept").unwrap();
        assert!(create(&t.0, "docs", true).unwrap().is_dir());
        for (name, folder) in [("notes.md", false), ("notes.md", true), ("docs", false)] {
            let e = create(&t.0, name, folder).unwrap_err();
            assert!(e.contains("already exists"), "{e}");
        }
        assert_eq!(fs::read(&file).unwrap(), b"kept");
        symlink("elsewhere", t.0.join("link")).unwrap();
        assert!(create(&t.0, "link", false).is_err());
        assert!(!t.0.join("elsewhere").exists());
        for name in ["", " ", ".", "..", "a/b", "/tmp/x"] {
            assert!(create(&t.0, name, false).is_err(), "{name:?}");
        }
    }

    #[test]
    fn reads_only_bounded_regular_files() {
        let t = Temp::new("read");
        let fifo = t.0.join("fifo");
        assert!(Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert!(matches!(read(&fifo).1, Content::Notice(_)));
        let big = t.0.join("big");
        fs::File::create(&big)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(matches!(read(&big).1, Content::Notice(s) if s.contains("5 MiB")));
        assert_eq!(read(&t.0.join("missing")).0, None);
    }

    #[test]
    fn changes_leave_other_lines_alone() {
        for (old, new) in [
            ("", ""),
            ("a", ""),
            ("", "é"),
            ("aé\nb", "aè\nb"),
            ("a\nb\nc\nd", "a\r\nb\r\nc\r\nd"),
            ("one\ntwo\n", "one\n1½\ntwo\n"),
        ] {
            let mut text: Vec<char> = old.chars().collect();
            for (start, end, with) in changes(old, new).into_iter().rev() {
                text.splice(start as usize..end as usize, with.chars());
            }
            assert_eq!(text.iter().collect::<String>(), new);
        }
        assert_eq!(
            changes("é\nb\nc\nd\n", "e\nb\nc\nD\n"),
            [(0, 2, "e\n".into()), (6, 8, "D\n".into())]
        );
    }
}
