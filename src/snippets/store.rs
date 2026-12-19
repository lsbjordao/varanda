use super::{
    binding::{owner, Check, Pane},
    state::{State, TTL},
};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
const MAX_STATE: usize = 13 << 20;
const PRIVATE: &str = "Private XDG_RUNTIME_DIR required (0700).";
const UNSAFE: &str = "Unsafe or damaged Reader state. Clear it and restart.";
pub const OFF: &str = "Integration off. Use varanda reader launch codex or claude, or /copy.";
pub const ENDED: &str = "Agent ended. Launch a new session.";
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn private(path: &Path) -> Check<()> {
    let m = fs::symlink_metadata(path).map_err(|_| PRIVATE)?;
    if !path.is_absolute()
        || !owner(&m)
        || !m.is_dir()
        || m.mode() & 0o777 != 0o700
        || fs::canonicalize(path).ok().as_deref() != Some(path)
    {
        return Err(PRIVATE);
    }
    Ok(())
}
pub struct Store {
    dir: PathBuf,
    _lock: File,
}
impl Store {
    pub fn open(create: bool) -> Check<Self> {
        let root = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or(PRIVATE)?;
        private(&root)?;
        let dir = root.join("varanda-reader");
        if create {
            if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&dir) {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(PRIVATE);
                }
            }
        } else if !dir.exists() {
            return Err(OFF);
        }
        private(&dir)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&dir)
            .map_err(|_| PRIVATE)?;
        for _ in 0..20 {
            if file.try_lock().is_ok() {
                return Ok(Self { dir, _lock: file });
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Err("Reader busy. Retry.")
    }
    fn path(&self, p: &Pane) -> PathBuf {
        self.dir.join(format!("{}.json", p.key))
    }
    pub fn version(&self, p: &Pane) -> Check<(u64, i64, i64)> {
        let m = self.path(p).symlink_metadata().map_err(|_| OFF)?;
        if !m.is_file() || !owner(&m) || m.nlink() != 1 || m.mode() & 0o777 != 0o600 {
            return Err(UNSAFE);
        }
        Ok((m.ino(), m.ctime(), m.ctime_nsec()))
    }
    fn read(file: &Path) -> Check<State> {
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(file)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    OFF
                } else {
                    UNSAFE
                }
            })?;
        let m = f.metadata().map_err(|_| UNSAFE)?;
        if !m.is_file()
            || !owner(&m)
            || m.nlink() != 1
            || m.mode() & 0o777 != 0o600
            || m.len() > MAX_STATE as u64
        {
            return Err(UNSAFE);
        }
        let mut bytes = vec![];
        f.take(MAX_STATE as u64)
            .read_to_end(&mut bytes)
            .map_err(|_| UNSAFE)?;
        let mut state: State = serde_json::from_slice(&bytes).map_err(|_| UNSAFE)?;
        // A pre-history launch can still have one answer when upgraded.
        if state.current.number == 0 && state.received > 0 {
            state.current.number = 1;
        }
        Ok(state)
    }
    pub fn get(&self, p: &Pane) -> Check<State> {
        let mut state = Self::read(&self.path(p))?;
        if !state.agent.under(p.root) {
            self.remove(p)?;
            return Err(ENDED);
        }
        if state.expired(now()) {
            state.reset("Response expired. Ask again.");
            self.save(p, &mut state)?;
        }
        Ok(state)
    }
    pub fn remove(&self, p: &Pane) -> Check<()> {
        fs::remove_file(self.path(p)).map_err(|_| UNSAFE)
    }
    pub fn save(&self, p: &Pane, state: &mut State) -> Check<()> {
        self.write(&self.path(p), state)
    }
    fn encode(state: &mut State, limit: usize) -> Check<Vec<u8>> {
        // Bound the serialized file, including JSON escapes. Keep whole turns
        // and their original numbers so the viewer can indicate omissions.
        let mut bytes = serde_json::to_vec(state).map_err(|_| UNSAFE)?;
        if bytes.len() > limit {
            let mut size = bytes.len();
            let mut skip = 0;
            for turn in &state.previous {
                size -= serde_json::to_vec(turn).map_err(|_| UNSAFE)?.len();
                skip += 1;
                if size <= limit {
                    break;
                }
            }
            state.previous.drain(..skip);
            bytes = serde_json::to_vec(state).map_err(|_| UNSAFE)?;
            if bytes.len() > limit {
                return Err(UNSAFE);
            }
        }
        Ok(bytes)
    }
    fn write(&self, file: &Path, state: &mut State) -> Check<()> {
        if let Ok(m) = file.symlink_metadata() {
            if !m.is_file() || !owner(&m) || m.nlink() != 1 || m.mode() & 0o777 != 0o600 {
                return Err(UNSAFE);
            }
        }
        let bytes = Self::encode(state, MAX_STATE)?;
        let tmp = file.with_extension(format!("tmp-{}", crate::uid()));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|_| UNSAFE)?;
        if f.write_all(&bytes)
            .and_then(|_| fs::rename(&tmp, file))
            .is_err()
        {
            let _ = fs::remove_file(tmp);
            let _ = fs::remove_file(file);
            return Err(UNSAFE);
        }
        Ok(())
    }
    pub fn downgrade(&self) -> Check<()> {
        for entry in fs::read_dir(&self.dir).map_err(|_| PRIVATE)? {
            let path = entry.map_err(|_| PRIVATE)?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                let mut state = Self::read(&path)?;
                if state.full {
                    state.full = false;
                    state.reset("Snippets only. Waiting for the next response.");
                    self.write(&path, &mut state)?;
                }
            }
        }
        Ok(())
    }
    pub fn clean(&self, all: bool) -> Check<()> {
        for entry in fs::read_dir(&self.dir).map_err(|_| PRIVATE)? {
            let path = entry.map_err(|_| PRIVATE)?.path();
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((key, ext)) = name.split_once('.') else {
                continue;
            };
            if key.split('-').count() != 6 || !key.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            {
                continue;
            }
            let tmp = ext.starts_with("tmp-");
            if !tmp && ext != "json" {
                continue;
            }
            let stale = path
                .symlink_metadata()
                .ok()
                .is_some_and(|m| now().saturating_sub(m.mtime() as u64) >= TTL);
            if all || tmp || (stale && Self::read(&path).is_ok_and(|s| !s.agent.live())) {
                fs::remove_file(path).map_err(|_| UNSAFE)?;
            } else if stale {
                if let Ok(mut s) = Self::read(&path) {
                    if s.expired(now()) {
                        s.reset("Response expired. Ask again.");
                        self.write(&path, &mut s)?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::{binding::Process, state::Provider};
    use serde_json::json;

    #[test]
    fn trim_only_whole_turns_by_encoded_size() {
        let mut state = State::new(
            Provider::Claude,
            true,
            "run".into(),
            Process::current().unwrap(),
        );
        state.event(
            &json!({"session_id":"s","hook_event_name":"SessionStart","source":"startup"}),
            1,
        );
        for n in 1..=3 {
            state.event(&json!({"session_id":"s","hook_event_name":"UserPromptSubmit","prompt":format!("prompt {n}")}), 2);
            state.event(
                &json!({"session_id":"s","hook_event_name":"Stop","last_assistant_message":"\
".repeat(128)}),
                3,
            );
        }
        let limit = serde_json::to_vec(&state).unwrap().len() - 1;
        let bytes = Store::encode(&mut state, limit).unwrap();
        assert!(bytes.len() <= limit);
        let saved: State = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.previous.len(), 1);
        assert_eq!(saved.previous[0].number, 2);
        assert_eq!(saved.current.number, 3);
        assert_eq!(saved.current.prompt.as_deref(), Some("prompt 3"));
    }
}
