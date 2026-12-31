//! The folder an archive extracts into. Whatever the archive says, nothing
//! lands outside: names lose their `..` and their leading `/`, and links are
//! made last, once nothing more is written, so no file goes through one.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, FileTimes, OpenOptions};
use std::io::{self, Read, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use super::{Fault, Job, reason};

/// What an archive records about a file, besides what's in it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Details {
    /// Its permissions; the umask still applies.
    pub mode: Option<u32>,
    pub modified: Option<SystemTime>,
}

pub struct Folder<'a> {
    root: &'a Path,
    job: &'a Job,
    /// Links to make at the end, and where each leads.
    links: Vec<(PathBuf, OsString)>,
    /// Folders' times, which writing in them changes.
    times: Vec<(PathBuf, SystemTime)>,
    buffer: Vec<u8>,
}

impl<'a> Folder<'a> {
    pub fn new(root: &'a Path, job: &'a Job) -> Self {
        Self {
            root,
            job,
            links: Vec::new(),
            times: Vec::new(),
            buffer: vec![0; 64 * 1024],
        }
    }

    /// Makes the folder `name`.
    pub fn folder(&mut self, name: &[u8], details: Details) -> Result<(), Fault> {
        let Some(path) = self.place(name) else {
            return Ok(());
        };
        self.links.retain(|(link, _)| *link != path);
        // Its owner keeps the way in, to write in it now and to remove it
        // later.
        let mode = details.mode.unwrap_or(0o777) & 0o777 | 0o700;
        self.parent(&path)?;
        let made = DirBuilder::new().mode(mode).create(&path);
        match made {
            // A file came first and made it, or it's in there twice.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => {
                let now = fs::metadata(&path).map(|found| found.permissions().mode());
                if let Ok(now) = now {
                    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(now & mode));
                }
            }
            made => made.map_err(|error| self.unwritable(&path, &error))?,
        }
        if let Some(modified) = details.modified {
            self.times.push((path, modified));
        }
        Ok(())
    }

    /// Writes the file `name` from what `from` reads. An error reading is
    /// [`Fault::Damaged`].
    pub fn file(
        &mut self,
        name: &[u8],
        from: &mut dyn Read,
        details: Details,
    ) -> Result<(), Fault> {
        let Some(path) = self.place(name) else {
            return Ok(());
        };
        self.links.retain(|(link, _)| *link != path);
        self.parent(&path)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(
            details
                .mode
                .map(|mode| mode & 0o777)
                .filter(|mode| *mode != 0)
                .unwrap_or(0o666),
        );
        let mut file = match options.open(&path) {
            // It's in there twice, as a tar added to has it: the last counts.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                fs::remove_file(&path).and_then(|()| options.open(&path))
            }
            file => file,
        }
        .map_err(|error| self.unwritable(&path, &error))?;
        loop {
            let read = self.job.go_on().and_then(|()| from.read(&mut self.buffer));
            let count = match read {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Fault::Damaged(error.to_string())),
            };
            file.write_all(&self.buffer[..count])
                .map_err(|error| self.unwritable(&path, &error))?;
        }
        if let Some(modified) = details.modified {
            let _ = file.set_times(FileTimes::new().set_modified(modified));
        }
        Ok(())
    }

    /// Keeps the symbolic link `name`, to `target`, for the end.
    pub fn link(&mut self, name: &[u8], target: &[u8]) {
        // No file's name holds a zero byte, and a link leads somewhere.
        if let Some(path) = self.place(name)
            && !target.is_empty()
            && !target.contains(&0)
        {
            self.links.retain(|(link, _)| *link != path);
            self.links
                .push((path, OsStr::from_bytes(target).to_owned()));
        }
    }

    /// Makes `name` the same file as `target`, one the archive had earlier.
    pub fn same(&mut self, name: &[u8], target: &[u8]) -> Result<(), Fault> {
        let (Some(path), Some(target)) = (self.place(name), self.place(target)) else {
            return Ok(());
        };
        if path == target {
            return Ok(());
        }
        // The same as a link: another one like it.
        if let Some((_, leads)) = self.links.iter().find(|(link, _)| *link == target) {
            let leads = leads.clone();
            self.links.retain(|(link, _)| *link != path);
            self.links.push((path, leads));
            return Ok(());
        }
        self.parent(&path)?;
        let _ = fs::remove_file(&path);
        fs::hard_link(&target, &path)
            // Not every disk has hard links.
            .or_else(|error| match error.kind() {
                io::ErrorKind::NotFound => Err(error),
                _ => fs::copy(&target, &path).map(drop),
            })
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => Fault::Damaged(format!(
                    "{} is the same as a file it doesn't have",
                    path.display()
                )),
                _ => self.unwritable(&path, &error),
            })
    }

    /// Makes the links, then sets the folders' times, the deepest first.
    pub fn finish(mut self) -> Result<(), Fault> {
        for (path, target) in std::mem::take(&mut self.links) {
            self.parent(&path)?;
            // A folder with files in it stays, and the link is left out.
            if fs::symlink_metadata(&path).is_ok_and(|found| found.is_dir())
                && fs::remove_dir(&path).is_err()
            {
                continue;
            }
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink(&target, &path)
                .map_err(|error| self.unwritable(&path, &error))?;
        }
        self.times.sort_by(|(a, _), (b, _)| b.cmp(a));
        for (path, modified) in &self.times {
            // A link may have taken its place.
            if fs::symlink_metadata(path).is_ok_and(|found| found.is_dir()) {
                let _ = File::open(path)
                    .and_then(|folder| folder.set_times(FileTimes::new().set_modified(*modified)));
            }
        }
        Ok(())
    }

    /// Where `name` goes. None for the folder itself, like a tar's `./`.
    fn place(&self, name: &[u8]) -> Option<PathBuf> {
        let mut path = PathBuf::new();
        for part in Path::new(OsStr::from_bytes(name)).components() {
            if let Component::Normal(part) = part {
                path.push(part);
            }
        }
        (!path.as_os_str().is_empty()).then(|| self.root.join(path))
    }

    /// Makes the folders above `path` that aren't there.
    fn parent(&self, path: &Path) -> Result<(), Fault> {
        match path.parent() {
            Some(parent) => fs::create_dir_all(parent).map_err(|e| self.unwritable(parent, &e)),
            None => Ok(()),
        }
    }

    fn unwritable(&self, path: &Path, error: &io::Error) -> Fault {
        let name = path.strip_prefix(self.root).unwrap_or(path);
        Fault::Said(format!("Can't write {}: {}", name.display(), reason(error)))
    }
}

/// A name from an archive made on Windows, where some programs write `\`
/// between folders, with `/` there instead.
pub fn slashes(name: &[u8]) -> Vec<u8> {
    let mut name = name.to_vec();
    if !name.contains(&b'/') {
        for byte in &mut name {
            if *byte == b'\\' {
                *byte = b'/';
            }
        }
    }
    name
}
