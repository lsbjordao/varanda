use super::{
    binding::{owner, Process},
    Result,
};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn uuid() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/uuid")?
        .trim()
        .into())
}

pub fn checked(path: &Path) -> Result<&str> {
    let s = path.to_str().ok_or("File names must be UTF-8.")?;
    if !path.is_absolute()
        || s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return Err("Unsafe path. Use an absolute path without control characters.".into());
    }
    Ok(s)
}

fn private_directory(path: &Path) -> Result<()> {
    if let Err(e) = fs::DirBuilder::new().mode(0o700).create(path) {
        if e.kind() != ErrorKind::AlreadyExists {
            return Err(e.into());
        }
    }
    let m = path.symlink_metadata()?;
    if !m.is_dir() || !owner(&m) || m.mode() & 0o777 != 0o700 || path.canonicalize()? != path {
        return Err(format!("Expected a private directory (0700) at {}", path.display()).into());
    }
    Ok(())
}

fn git_worktree(dir: &Path) -> bool {
    let marker = dir.join(".git");
    marker.is_file() || marker.join("HEAD").is_file()
}

pub fn root() -> Result<PathBuf> {
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .ok_or("No cache directory.")?;
    checked(&base)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&base)?;
    let parent = base.canonicalize()?.join("varanda");
    let root = parent.join("attachments");
    if root.ancestors().any(git_worktree) {
        return Err("Choose an XDG cache outside a Git repository.".into());
    }
    private_directory(&parent)?;
    private_directory(&root)?;
    Ok(root)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Capture {
    name: String,
    inode: u64,
    device: u64,
}
impl Capture {
    fn valid(&self) -> bool {
        let Some((uuid, ext)) = self
            .name
            .strip_prefix("capture-")
            .and_then(|s| s.split_once('.'))
        else {
            return false;
        };
        uuid.len() == 36
            && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
            && matches!(ext, "png" | "jpg" | "webp")
    }
    fn matches(&self, m: &fs::Metadata) -> bool {
        self.valid()
            && owner(m)
            && m.is_file()
            && m.nlink() == 1
            && m.mode() & 0o777 == 0o600
            && m.ino() == self.inode
            && m.dev() == self.device
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Item {
    Original(PathBuf),
    Managed(Capture),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    boot: String,
    root: Process,
}
impl Session {
    pub fn new(root: Process) -> Result<Self> {
        Ok(Self {
            root,
            boot: fs::read_to_string("/proc/sys/kernel/random/boot_id")?,
        })
    }
    fn active(&self) -> bool {
        let Ok(current) = fs::read_to_string("/proc/sys/kernel/random/boot_id") else {
            return true;
        };
        if current != self.boot {
            return false;
        }
        // A permission error or temporarily unreadable proc entry is not proof of exit.
        match Process::read(self.root.pid) {
            Some((process, _)) => process == self.root,
            None => {
                !matches!(fs::metadata(format!("/proc/{}",self.root.pid)), Err(e) if e.kind()==ErrorKind::NotFound)
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Retired {
    capture: Capture,
    session: Option<Session>,
    orphaned: Option<u64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Manifest {
    pending: Vec<Item>,
    retired: Vec<Retired>,
    // Written before paste-buffer. Never replay an ambiguous event.
    sending: Option<(usize, Session)>,
}

pub struct Store {
    dir: PathBuf,
    lock: File,
    state: Manifest,
}

fn create(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?)
}

impl Store {
    pub fn open(root: &Path, uid: &str) -> Result<Self> {
        if !crate::valid(uid) {
            return Err("Invalid terminal ID.".into());
        }
        let dir = root.join(uid);
        private_directory(&dir)?;
        if git_worktree(&dir) {
            return Err("Attachment tray is a Git working tree.".into());
        }
        let lock = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&dir)?;
        lock.try_lock()
            .map_err(|_| "This attachment tray is already open.")?;
        let mut store = Self {
            dir,
            lock,
            state: Manifest::default(),
        };
        let path = store.local("tray.json");
        match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
        {
            Ok(file) => {
                let m = file.metadata()?;
                if !owner(&m) || !m.is_file() || m.nlink() != 1 || m.mode() & 0o777 != 0o600 {
                    return Err("Unsafe attachment manifest.".into());
                }
                store.state = serde_json::from_reader(file)?;
                if store
                    .state
                    .sending
                    .as_ref()
                    .is_some_and(|(n, _)| *n == 0 || *n > store.state.pending.len())
                {
                    return Err("Damaged attachment journal.".into());
                }
                for item in &store.state.pending {
                    match item {
                        Item::Original(p) => {
                            checked(p)?;
                        }
                        Item::Managed(c) if !c.valid() => return Err("Invalid capture ID.".into()),
                        _ => {}
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(store)
    }
    // All mutations, especially unlink, are relative to the locked directory inode.
    fn local(&self, name: &str) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.lock.as_raw_fd())).join(name)
    }
    fn commit(&mut self, next: Manifest) -> Result<()> {
        let temp = self.local(&format!(".{}.tmp", uuid()?));
        let mut file = create(&temp)?;
        let result = (|| -> Result<()> {
            serde_json::to_writer(&mut file, &next)?;
            file.flush()?;
            file.sync_all()?;
            fs::rename(&temp, self.local("tray.json"))?;
            self.state = next;
            self.lock.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.state
            .pending
            .iter()
            .map(|item| match item {
                Item::Original(p) => p.clone(),
                Item::Managed(c) => self.dir.join(&c.name),
            })
            .collect()
    }
    pub fn check_file(&self, i: usize) -> Result<PathBuf> {
        let item = &self.state.pending[i];
        let path = match item {
            Item::Original(p) => p.clone(),
            Item::Managed(c) => {
                let path = self.dir.join(&c.name);
                if !c.matches(&path.symlink_metadata()?) {
                    return Err("Capture replaced or unsafe.".into());
                }
                path
            }
        };
        checked(&path)?;
        readable(&path)?;
        Ok(path)
    }
    pub fn uncertain(&self) -> usize {
        self.state.sending.as_ref().map_or(0, |s| s.0)
    }
    fn editable(&self) -> Result<()> {
        if self.uncertain() != 0 {
            return Err("Review the interrupted paste first.".into());
        }
        Ok(())
    }
    pub fn add(&mut self, paths: Vec<PathBuf>) -> Result<usize> {
        self.editable()?;
        let mut next = self.state.clone();
        let mut seen: std::collections::HashSet<_> = self.paths().into_iter().collect();
        for path in paths {
            checked(&path)?;
            readable(&path)?;
            if path.canonicalize()?.starts_with(self.dir.parent().unwrap()) {
                return Err(
                    "Use the clipboard to add a new capture. Cache files are private.".into(),
                );
            }
            if seen.insert(path.clone()) {
                next.pending.push(Item::Original(path));
            }
        }
        let n = next.pending.len() - self.state.pending.len();
        self.commit(next)?;
        Ok(n)
    }
    pub fn capture(&mut self, bytes: &[u8]) -> Result<()> {
        self.editable()?;
        let ext = match image::guess_format(bytes)? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::WebP => "webp",
            _ => return Err("Use PNG, JPEG or WebP.".into()),
        };
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()?
            .into_dimensions()?;
        let name = format!("capture-{}.{ext}", uuid()?);
        let path = self.local(&name);
        let mut file = create(&path)?;
        let m = file.metadata()?;
        let mut next = self.state.clone();
        next.pending.push(Item::Managed(Capture {
            name,
            inode: m.ino(),
            device: m.dev(),
        }));
        let before = self.state.pending.len();
        let result = file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(Into::into)
            .and_then(|_| self.commit(next));
        // A failed directory sync may follow a successful rename.
        if result.is_err() && self.state.pending.len() == before {
            let _ = fs::remove_file(path);
        }
        result
    }
    pub fn move_item(&mut self, i: usize, j: usize) -> Result<()> {
        self.editable()?;
        let mut next = self.state.clone();
        if i >= next.pending.len() || j >= next.pending.len() {
            return Err("Invalid position.".into());
        }
        next.pending.swap(i, j);
        self.commit(next)
    }
    pub fn remove(&mut self, index: Option<usize>) -> Result<()> {
        self.editable()?;
        let range = match index {
            Some(i) if i < self.state.pending.len() => i..i + 1,
            None => 0..self.state.pending.len(),
            _ => return Err("Invalid item.".into()),
        };
        self.retire(range, None)
    }
    fn retire(&mut self, range: std::ops::Range<usize>, session: Option<Session>) -> Result<()> {
        let mut next = self.state.clone();
        for item in next.pending.drain(range) {
            if let Item::Managed(capture) = item {
                next.retired.push(Retired {
                    capture,
                    orphaned: session.is_none().then(now),
                    session: session.clone(),
                });
            }
        }
        next.sending = None;
        self.commit(next)
    }
    pub fn begin(&mut self, n: usize, session: Session) -> Result<()> {
        self.editable()?;
        if n == 0 || n > self.state.pending.len() {
            return Err("Invalid paste size.".into());
        }
        let mut next = self.state.clone();
        next.sending = Some((n, session));
        self.commit(next)
    }
    pub fn resolve(&mut self, delivered: bool) -> Result<()> {
        let (n, session) = self.state.sending.clone().ok_or("No interrupted paste.")?;
        if delivered {
            self.retire(0..n, Some(session))
        } else {
            let mut next = self.state.clone();
            next.sending = None;
            self.commit(next)
        }
    }
    pub fn expire(&mut self) -> Result<usize> {
        let days = env::var("VARANDA_ATTACHMENT_RETENTION_DAYS")
            .unwrap_or_else(|_| "7".into())
            .parse::<u64>()?;
        self.clean(now(), days.saturating_mul(86400))
    }
    fn clean(&mut self, at: u64, retention: u64) -> Result<usize> {
        let mut next = self.state.clone();
        let mut removed = 0;
        let mut changed = false;
        next.retired.retain_mut(|entry| {
            if entry.session.as_ref().is_some_and(Session::active) {
                return true;
            }
            let since = *entry.orphaned.get_or_insert_with(|| {
                changed = true;
                at
            });
            let c = &entry.capture;
            if !c.valid() || at.saturating_sub(since) < retention {
                return true;
            }
            let path = self.local(&c.name);
            match path.symlink_metadata() {
                Ok(m) if c.matches(&m) && fs::remove_file(&path).is_ok() => {
                    removed += 1;
                    changed = true;
                    false
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    changed = true;
                    false
                }
                _ => true,
            }
        });
        if changed {
            self.commit(next)?;
        }
        Ok(removed)
    }
}

fn readable(path: &Path) -> Result<()> {
    if !path.metadata().is_ok_and(|m| m.is_file())
        || OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .is_err()
    {
        return Err(format!("Missing or unreadable file — {}", path.display()).into());
    }
    Ok(())
}

pub fn cleanup(root: &Path, manual: bool) -> Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(uid) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Ok(mut store) = Store::open(root, &uid) {
            removed += if manual {
                store.clean(now(), 0)?
            } else {
                store.expire()?
            };
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Cursor, os::unix::fs::symlink};
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let p = env::temp_dir().join(uuid().unwrap());
            private_directory(&p).unwrap();
            private_directory(&p.join("cache")).unwrap();
            Self(p)
        }
        fn open(&self, id: &str) -> Store {
            Store::open(&self.0.join("cache"), id).unwrap()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn png(i: u8) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(16, 8, image::Rgb([i, 2, 3]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }
    fn session() -> Session {
        Session::new(Process::current().unwrap()).unwrap()
    }

    #[test]
    fn git_markers() {
        let tmp = Temp::new();
        fs::create_dir(tmp.0.join(".git")).unwrap();
        assert!(!git_worktree(&tmp.0));
        fs::write(tmp.0.join(".git/HEAD"), "ref: refs/heads/main").unwrap();
        assert!(git_worktree(&tmp.0));
        fs::write(tmp.0.join("cache/.git"), "gitdir: ../.git").unwrap();
        assert!(git_worktree(&tmp.0.join("cache")));
    }

    #[test]
    fn cumulative_restore_reorder_isolation_and_lock() {
        let tmp = Temp::new();
        let mut first = tmp.open("one");
        assert!(Store::open(&tmp.0.join("cache"), "one").is_err());
        for i in 0..10 {
            first.capture(&png(i)).unwrap();
        }
        let paths = first.paths();
        for (i, p) in paths.iter().enumerate() {
            assert_eq!(fs::read(p).unwrap(), png(i as u8));
            assert_eq!(p.metadata().unwrap().mode() & 0o777, 0o600);
        }
        first.move_item(1, 0).unwrap();
        first.remove(Some(2)).unwrap();
        assert!(tmp.open("two").paths().is_empty());
        drop(first);
        let mut restored = tmp.open("one");
        assert_eq!(restored.paths().len(), 9);
        assert_eq!(restored.paths()[0], paths[1]);
        assert_eq!(restored.clean(now(), 0).unwrap(), 1);
        assert!(!paths[2].exists());
        assert!(paths[1].exists());
    }

    #[test]
    fn original_duplicate_missing_large_and_unsafe() {
        let tmp = Temp::new();
        let mut store = tmp.open("abc");
        let p = tmp.0.join("café 新 d'água \"$.txt");
        File::create(&p).unwrap().set_len(1 << 34).unwrap();
        assert_eq!(store.add(vec![p.clone(), p.clone()]).unwrap(), 1);
        assert_eq!(store.check_file(0).unwrap(), p);
        store.remove(None).unwrap();
        store.clean(now(), 0).unwrap();
        assert_eq!(p.metadata().unwrap().len(), 1 << 34);
        store.add(vec![p.clone()]).unwrap();
        fs::remove_file(p).unwrap();
        assert!(store.check_file(0).is_err());
        for path in [
            "relative",
            "/tmp/a\nb",
            "/tmp/a\rb",
            "/tmp/\x1b[201~",
            "/a\u{009b}",
            "/a\u{202e}",
        ] {
            assert!(checked(Path::new(path)).is_err());
        }
    }

    #[test]
    fn partial_delivery_never_replays_an_uncertain_item() {
        let tmp = Temp::new();
        let mut store = tmp.open("one");
        for i in 1..=3 {
            store.capture(&png(i)).unwrap();
        }
        let paths = store.paths();
        store.begin(1, session()).unwrap();
        store.resolve(true).unwrap();
        store.begin(1, session()).unwrap();
        drop(store);
        let mut restored = tmp.open("one");
        assert_eq!(restored.paths(), paths[1..]);
        assert_eq!(restored.uncertain(), 1);
        assert!(restored.begin(1, session()).is_err());
        assert!(restored.remove(None).is_err());
        restored.resolve(false).unwrap();
        assert_eq!(restored.paths(), paths[1..]);
        assert_eq!(restored.clean(u64::MAX, 0).unwrap(), 0);
        assert!(paths.iter().all(|p| p.exists()));
    }

    #[test]
    fn retention_starts_after_exit_and_never_follows_links() {
        let tmp = Temp::new();
        let mut store = tmp.open("one");
        for i in 1..=3 {
            store.capture(&png(i)).unwrap();
        }
        let paths = store.paths();
        let mut previous = session();
        previous.boot = "previous boot".into();
        store.begin(3, previous).unwrap();
        store.resolve(true).unwrap();
        let original = tmp.0.join("original");
        fs::write(&original, "untouched").unwrap();
        fs::remove_file(&paths[1]).unwrap();
        symlink(&original, &paths[1]).unwrap();
        fs::hard_link(&paths[2], tmp.0.join("second-link")).unwrap();
        let week = 7 * 86400;
        assert_eq!(store.clean(100, week).unwrap(), 0);
        assert_eq!(store.clean(99 + week, week).unwrap(), 0);
        assert_eq!(store.clean(100 + week, week).unwrap(), 1);
        assert!(paths[1].is_symlink() && paths[2].exists());
        assert_eq!(fs::read_to_string(original).unwrap(), "untouched");
        symlink(&tmp.0, tmp.0.join("cache/two")).unwrap();
        assert!(Store::open(&tmp.0.join("cache"), "two").is_err());
    }
}
