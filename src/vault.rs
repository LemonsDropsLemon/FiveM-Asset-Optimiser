//! The only module that creates or writes files: compressed files in a private temp folder,
//! backups in the Squeeze Textures folder, and `replace_original`, which the person confirms.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

/// Size and modified time of a file when it was read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp {
    len: u64,
    modified: SystemTime,
}

impl Stamp {
    /// `None` for links, folders, or file systems without modified times.
    pub fn of(meta: &fs::Metadata) -> Option<Self> {
        meta.is_file().then(|| meta.modified().ok()).flatten().map(|modified| Stamp { len: meta.len(), modified })
    }
}

const SESSION: &str = "squeeze-textures-session-";
const LOCK: &str = "session.lock";

#[derive(Clone, Debug)]
pub struct Vault {
    /// Lasting folder, used only for backups.
    root: PathBuf,
    /// Temporary folder for compressed files, removed when the app closes.
    session: Arc<Session>,
}

#[derive(Debug)]
struct Session {
    dir: PathBuf,
    lock: Mutex<Option<File>>,
}

impl Session {
    fn start(temp: &Path) -> io::Result<Self> {
        remove_left_behind(temp);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = temp.join(format!("{SESSION}{}-{nanos}", std::process::id()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        // Fails if anything is already there, so a planted folder or link is never used.
        builder.create(&dir)?;
        let lock = OpenOptions::new().write(true).create_new(true).open(dir.join(LOCK))?;
        lock.try_lock()?;
        Ok(Session {
            dir,
            lock: Mutex::new(Some(lock)),
        })
    }

    fn remove(&self) {
        // Windows cannot delete an open file, so release the lock first.
        if let Ok(mut lock) = self.lock.lock() {
            lock.take();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Clears folders from runs that ended without tidying up (power cut, forced shutdown, crash).
/// A running copy of the app keeps its lock file locked, so its folder is left alone.
fn remove_left_behind(temp: &Path) {
    let Ok(entries) = fs::read_dir(temp) else { return };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(SESSION) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let lock = entry.path().join(LOCK);
        if !fs::symlink_metadata(&lock).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(file) = OpenOptions::new().write(true).open(&lock) else { continue };
        if file.try_lock().is_ok() {
            drop(file);
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn refuse(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, what.to_owned())
}

/// Creates one directory level and refuses links or junctions that could lead elsewhere.
fn real_dir(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(refuse("A link or file is in the way inside the Squeeze Textures folder"));
    }
    Ok(())
}

impl Vault {
    /// Compressed files go to the system temp folder; backups to `<home>/Squeeze Textures`,
    /// which is only created once a backup is made.
    pub fn open() -> io::Result<Self> {
        let home = std::env::home_dir().filter(|p| p.is_absolute()).ok_or_else(|| refuse("No home folder found"))?;
        Self::at(home.join("Squeeze Textures"), &std::env::temp_dir())
    }

    pub fn at(root: PathBuf, temp: &Path) -> io::Result<Self> {
        let session = Arc::new(Session::start(temp)?);
        let vault = Vault { root, session };
        real_dir(&vault.output())?;
        Ok(vault)
    }

    pub fn output(&self) -> PathBuf {
        self.session.dir.join("Output")
    }

    /// Deletes the temporary compressed files.
    pub fn clean_up(&self) {
        self.session.remove();
    }

    pub fn backups(&self) -> PathBuf {
        self.root.join("Backups")
    }

    /// Writes a new file at `Output/<run>/<rel>`. Existing files are never replaced,
    /// and names never change because FiveM looks textures up by file name.
    pub fn write_new(&self, run: &str, rel: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
        self.write_under(self.output(), run, rel, bytes)
    }

    fn write_under(&self, base: PathBuf, run: &str, rel: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
        let plain = |p: &Path| p.components().all(|c| matches!(c, Component::Normal(n) if !n.to_string_lossy().contains(['/', '\\', ':'])));
        if rel.as_os_str().is_empty() || !plain(rel) || !plain(Path::new(run)) {
            return Err(refuse("Unsafe file name"));
        }
        real_dir(&base)?;
        for copy in 1..100 {
            let mut dir = base.clone();
            if !run.is_empty() {
                dir.push(run);
                real_dir(&dir)?;
            }
            if copy > 1 {
                dir.push(format!("duplicate-{copy}"));
                real_dir(&dir)?;
            }
            for part in rel.parent().into_iter().flat_map(Path::components) {
                dir.push(part);
                real_dir(&dir)?;
            }
            let path = dir.join(rel.file_name().ok_or_else(|| refuse("Unsafe file name"))?);
            // create_new fails on anything already there, including a planted link.
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                        drop(file);
                        let _ = fs::remove_file(&path);
                        return Err(e);
                    }
                    return Ok(path);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(refuse("Too many files with the same name"))
    }

    /// A backup folder name that is not in use yet.
    pub fn backup_name(&self) -> String {
        (1..10_000)
            .map(|n| format!("backup-{n}"))
            .find(|name| !self.backups().join(name).exists())
            .unwrap_or_else(|| "backup".into())
    }

    /// Overwrites one original with its compressed copy. This is the only write outside the
    /// Squeeze Textures folder, and it is refused unless the original is still exactly what was read.
    pub fn replace_original(&self, original: &Path, seen: Stamp, compressed: &Path, backup: Option<(&str, &Path)>) -> io::Result<()> {
        if !original.extension().is_some_and(|e| e.eq_ignore_ascii_case("ytd")) {
            return Err(refuse("Not a .ytd file"));
        }
        let unchanged = || match Stamp::of(&fs::symlink_metadata(original)?) {
            Some(now) if now == seen => Ok(()),
            _ => Err(refuse("Changed since it was compressed")),
        };
        unchanged()?;
        if !compressed.starts_with(self.output()) || !fs::symlink_metadata(compressed)?.is_file() {
            return Err(refuse("The compressed copy is missing"));
        }
        let new = fs::read(compressed)?;
        if !new.starts_with(b"RSC7") {
            return Err(refuse("The compressed copy is damaged"));
        }
        if let Some((folder, rel)) = backup {
            let mut name = rel.as_os_str().to_owned();
            name.push(".bak");
            let old = fs::read(original)?;
            real_dir(&self.root)?;
            let saved = self.write_under(self.backups(), folder, Path::new(&name), &old)?;
            if fs::read(saved)? != old {
                return Err(refuse("The backup could not be verified"));
            }
        }
        // Stage beside the original, then rename over it, so a crash never leaves half a file.
        let mut staged = original.as_os_str().to_owned();
        staged.push(".squeeze-new");
        let staged = PathBuf::from(staged);
        let mut file = OpenOptions::new().write(true).create_new(true).open(&staged)?;
        let done = file.write_all(&new).and_then(|()| file.sync_all()).and_then(|()| {
            drop(file);
            unchanged()?;
            fs::rename(&staged, original)
        });
        if done.is_err() {
            let _ = fs::remove_file(&staged);
        }
        done
    }

    /// A fresh subfolder name when any of these files already exist in Output.
    pub fn run_name<'a>(&self, rels: impl Iterator<Item = &'a Path> + Clone) -> String {
        (1..10_000)
            .map(|n| if n == 1 { String::new() } else { format!("run-{n}") })
            .find(|run| !rels.clone().any(|r| self.output().join(run).join(r).exists()))
            .unwrap_or_default()
    }
}
