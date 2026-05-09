use anyhow::Result;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tracing::warn;

use crate::organizer;

struct PendingFile {
    last_size: u64,
    last_changed: Instant,
}

pub fn run(dir: PathBuf, delay: u64) -> Result<()> {
    let dir = dir.canonicalize()?;
    if !dir.is_dir() { anyhow::bail!("Not a directory: {}", dir.display()); }

    println!("smart_organizer — File Watcher");
    println!("Watching : {}", dir.display());
    println!("Delay    : {} seconds", delay);
    println!("Press Ctrl+C to stop.\n");

    let (tx, rx) = mpsc::channel::<Result<Event, notify::Error>>();
    let mut watcher = RecommendedWatcher::new(move |res| { let _ = tx.send(res); }, notify::Config::default())?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;

    let mut pending: HashMap<PathBuf, PendingFile> = HashMap::new();

    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Ok(event)) => handle_event(event, &mut pending),
            Ok(Err(e)) => warn!("Watcher error: {e}"),
            Err(mpsc::RecvTimeoutError::Timeout) => { }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        while let Ok(res) = rx.try_recv() {
            if let Ok(event) = res { handle_event(event, &mut pending); }
        }

        stabilize_and_process(&mut pending, &dir, delay);
    }
    Ok(())
}

fn handle_event(event: Event, pending: &mut HashMap<PathBuf, PendingFile>) {
    let relevant = matches!(
        event.kind,
        EventKind::Create(notify::event::CreateKind::File)
            | EventKind::Modify(notify::event::ModifyKind::Data(_))
            | EventKind::Modify(notify::event::ModifyKind::Name(_))
    );

    if !relevant { return; }

    for path in event.paths {
        if !path.is_file() || organizer::is_temp_file(&path) { continue; }
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

        pending.entry(path.clone())
            .and_modify(|pf| pf.last_changed = Instant::now())
            .or_insert_with(|| PendingFile { last_size: size, last_changed: Instant::now() });
    }
}

fn stabilize_and_process(pending: &mut HashMap<PathBuf, PendingFile>, watch_dir: &Path, delay_secs: u64) {
    let now = Instant::now();
    let threshold = Duration::from_secs(delay_secs);
    let mut ready = Vec::new();
    let mut stale = Vec::new();

    for (path, pf) in pending.iter_mut() {
        match std::fs::metadata(path) {
            Ok(meta) => {
                let current = meta.len();
                if current != pf.last_size {
                    pf.last_size = current;
                    pf.last_changed = now;
                } else if now.duration_since(pf.last_changed) >= threshold {
                    ready.push(path.clone());
                }
            }
            Err(_) => stale.push(path.clone()),
        }
    }

    for p in stale { pending.remove(&p); }

    for path in ready {
        pending.remove(&path);
        let folder = organizer::destination_folder(&path);
        match organizer::safe_move(&path, &watch_dir.join(folder)) {
            Ok(_dest) => println!("  {}  →  {}/", path.file_name().unwrap().to_string_lossy(), folder),
            Err(e) => warn!("Could not move {}: {}", path.display(), e),
        }
    }
}
