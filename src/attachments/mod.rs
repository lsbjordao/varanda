mod delivery;
mod store;
mod ui;
use crate::snippets::binding;
use delivery::{AttachmentDelivery, BracketedPaste, Mode, Target};
use std::{path::PathBuf, sync::mpsc};
use store::Store;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub fn run(args: &[String]) -> crate::Result<()> {
    dispatch(args).map_err(|e| e.to_string())
}
fn dispatch(args: &[String]) -> Result<()> {
    match args {
        [action] if action == "clean" => {
            let n = store::cleanup(&store::root()?, true)?;
            println!("Removed {n} orphaned captures.");
            Ok(())
        }
        [action, p] if action == "open" => {
            let pane =
                binding::Pane::resolve(p).map_err(|_| "This Varanda pane is unavailable.")?;
            let target = Target::capture(&pane).ok();
            let root = store::root()?;
            let store = Store::open(&root, &pane.uid)?;
            std::thread::spawn(move || {
                let _ = store::cleanup(&root, false);
            });
            ui::open(pane, store, target)
        }
        _ => Err("Use Attach in the toolbar or varanda attachments clean.".into()),
    }
}

// Restoring a saved workspace creates new processes with the original @uid.
pub fn restore_count(pane: &str, uid: &str) {
    let Ok(root) = store::root() else { return };
    if !root.join(uid).is_dir() {
        return;
    }
    if let Ok(store) = Store::open(&root, uid) {
        let n = store.paths().len();
        if n != 0 {
            let _ = binding::query(&[
                "set-option",
                "-p",
                "-t",
                pane,
                "@varanda_attachments",
                &n.to_string(),
            ]);
        }
    }
}

enum Action {
    Open,
    Add(Vec<PathBuf>),
    Capture(Vec<u8>),
    Move(usize, usize),
    Remove(Option<usize>),
    Deliver(Mode),
    Resolve(bool),
}

struct View {
    rows: Vec<(PathBuf, Option<u64>)>,
    uncertain: usize,
    status: String,
    delivered: bool,
}

fn update(store: &mut Store, delivery: Option<&BracketedPaste>, action: Action) -> Result<String> {
    match action {
        Action::Open => {
            store.expire()?;
        }
        Action::Add(paths) => {
            let total = paths.len();
            let n = store.add(paths)?;
            if n != total {
                return Ok(format!("Added {n} · Skipped {} duplicates", total - n));
            }
        }
        Action::Capture(bytes) => store.capture(&bytes)?,
        Action::Move(i, j) => store.move_item(i, j)?,
        Action::Remove(index) => store.remove(index)?,
        Action::Resolve(delivered) => store.resolve(delivered)?,
        Action::Deliver(mode) => {
            let n = delivery
                .ok_or("Reopen Attach at a local prompt.")?
                .deliver(store, mode)?;
            return Ok(format!(
                "Pasted {n} paths. Check the prompt for image markers."
            ));
        }
    }
    Ok(String::new())
}

fn worker(
    pane: binding::Pane,
    mut store: Store,
    target: Option<Target>,
    rx: mpsc::Receiver<Action>,
    tx: mpsc::Sender<View>,
) {
    let delivery = target.map(BracketedPaste);
    for action in rx {
        let sending = matches!(action, Action::Deliver(_));
        let before = store.paths().len();
        let result = update(&mut store, delivery.as_ref(), action);
        let delivered = sending && result.is_ok();
        let paths = store.paths();
        let status = match result {
            Ok(s) => s,
            Err(e) if sending => format!("{} of {before} pasted. {e}", before - paths.len()),
            Err(e) => e.to_string(),
        };
        if binding::Pane::resolve(&pane.id)
            .is_ok_and(|current| current.key == pane.key && current.uid == pane.uid)
        {
            let _ = binding::query(&[
                "set-option",
                "-p",
                "-t",
                &pane.id,
                "@varanda_attachments",
                &paths.len().to_string(),
            ]);
        }
        let rows = paths
            .into_iter()
            .map(|p| {
                let size = p.metadata().ok().filter(|m| m.is_file()).map(|m| m.len());
                (p, size)
            })
            .collect();
        if tx
            .send(View {
                rows,
                uncertain: store.uncertain(),
                status,
                delivered,
            })
            .is_err()
        {
            break;
        }
    }
}
