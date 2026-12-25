//! Finding input files (read only) and compressing them on worker threads.

use crate::{
    engine,
    vault::{Stamp, Vault},
};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
};

pub const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 32;
const MAX_VISITS: usize = 500_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub path: PathBuf,
    /// Path shown in the list and recreated under Output.
    pub rel: PathBuf,
    pub size: u64,
}

fn is_ytd(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
}

/// Expands files and folders into .ytd inputs. Links inside folders are not followed.
/// Returns the inputs and how many other or oversized files were skipped.
pub fn collect(roots: &[PathBuf], max_size: u64) -> (Vec<Input>, usize) {
    let (mut found, mut skipped, mut visits) = (Vec::new(), 0, 0);
    for root in roots {
        let base = PathBuf::from(root.file_name().unwrap_or_default());
        let mut stack = vec![(root.clone(), base, 0)];
        while let Some((path, rel, depth)) = stack.pop() {
            visits += 1;
            if found.len() >= MAX_FILES || visits > MAX_VISITS {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.is_dir() && depth < MAX_DEPTH {
                let Ok(entries) = fs::read_dir(&path) else { continue };
                for e in entries.flatten() {
                    stack.push((e.path(), rel.join(e.file_name()), depth + 1));
                }
            } else if meta.is_file() && is_ytd(&path) && meta.len() <= max_size && !rel.as_os_str().is_empty() {
                found.push(Input { path, rel, size: meta.len() });
            } else if meta.is_file() {
                skipped += 1;
            }
        }
    }
    found.sort_by(|a, b| a.rel.cmp(&b.rel));
    (found, skipped)
}

#[derive(Clone, Debug)]
pub struct Finished {
    pub size: u64,
    pub note: String,
    pub output: PathBuf,
    /// The original as it was when read.
    pub seen: Option<Stamp>,
}

pub enum Event {
    Progress(u64, u8),
    Done(u64, Result<Finished, String>),
}

fn run_one(input: &Input, opts: &engine::Options, vault: &Vault, run: &str, progress: &dyn Fn(u8)) -> Result<Finished, String> {
    let mut buf = Vec::new();
    let file = File::open(&input.path).map_err(|e| format!("Could not read the file: {e}"))?;
    let seen = file.metadata().ok().and_then(|m| Stamp::of(&m));
    buf.try_reserve(input.size as usize).map_err(|_| "Not enough memory for this file".to_string())?;
    file.take(opts.max_input + 1).read_to_end(&mut buf).map_err(|e| format!("Could not read the file: {e}"))?;
    if buf.len() as u64 > opts.max_input {
        return Err("Larger than the file size limit in settings".into());
    }
    let done = engine::shrink(&buf, opts, progress)?;
    drop(buf);
    let output = vault.write_new(run, &input.rel, &done.bytes).map_err(|e| format!("Could not save: {e}"))?;
    Ok(Finished {
        size: done.bytes.len() as u64,
        note: done.note,
        output,
        seen,
    })
}

/// Overwrites originals one at a time and reports each result.
pub fn replace(list: Vec<(u64, Input, Finished)>, vault: Vault, backup: bool, tx: Sender<(u64, Result<(), String>)>, wake: impl Fn() + Send + 'static) {
    thread::spawn(move || {
        let folder = vault.backup_name();
        for (id, input, done) in list {
            let result = match done.seen {
                Some(seen) => vault
                    .replace_original(&input.path, seen, &done.output, backup.then_some((folder.as_str(), input.rel.as_path())))
                    .map_err(|e| e.to_string()),
                None => Err("Cannot tell whether this file has changed".into()),
            };
            let _ = tx.send((id, result));
            wake();
        }
    });
}

/// Starts `threads` workers. The channel closes when the last one finishes.
pub fn start(queue: Vec<(u64, Input)>, opts: engine::Options, vault: Vault, threads: usize, tx: Sender<Event>, wake: impl Fn() + Clone + Send + 'static) {
    let run = vault.run_name(queue.iter().map(|(_, i)| i.rel.as_path()));
    let threads = threads.clamp(1, queue.len().max(1));
    let queue = Arc::new(Mutex::new(VecDeque::from(queue)));
    for _ in 0..threads {
        let (queue, opts, vault, run, tx, wake) = (queue.clone(), opts.clone(), vault.clone(), run.clone(), tx.clone(), wake.clone());
        thread::spawn(move || {
            loop {
                let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some((id, input)) = next else { break };
                let progress = |p| {
                    let _ = tx.send(Event::Progress(id, p));
                    wake();
                };
                // A damaged file must never take the app down.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_one(&input, &opts, &vault, &run, &progress)))
                    .unwrap_or_else(|_| Err("This file is damaged, nothing was written".into()));
                let _ = tx.send(Event::Done(id, result));
                wake();
            }
        });
    }
}
