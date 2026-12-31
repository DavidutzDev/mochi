//! Archives, read and written in Mochi itself, with no program and no
//! system library: ZIP, 7z, tar and its compressed forms both ways, and RAR
//! to read. What a file is comes from its first bytes, not its name, so a
//! ZIP called `.rar` opens too.
//!
//! Everything here blocks: it runs on a thread of its own, sees through its
//! [`Job`] that it's told to stop, and says there how far it is.

mod folder;
mod local;
mod read;
mod write;

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::{DirBuilderExt as _, FileExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

pub use write::pack;

/// Why an archive wasn't extracted, or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It has a password, and none of those given opens it.
    Locked,
    /// It was told to stop.
    Stopped,
    /// What went wrong, to show.
    Said(String),
}

/// What a running extraction or packing answers to: when to stop, and whom
/// to tell how far it is, from 0 to 1.
#[derive(Clone)]
pub struct Job {
    stop: Arc<AtomicBool>,
    report: Arc<dyn Fn(f64) + Send + Sync>,
}

impl Job {
    pub fn new(stop: Arc<AtomicBool>, report: impl Fn(f64) + Send + Sync + 'static) -> Self {
        Self {
            stop,
            report: Arc::new(report),
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// An error once it's told to stop, for the readers and writers that
    /// only pass `io::Error` on. [`Tally::settle`] turns it into
    /// [`Failure::Stopped`].
    fn go_on(&self) -> io::Result<()> {
        if self.stopped() {
            // Not `Interrupted`: readers try again on that.
            Err(io::Error::other("stopped"))
        } else {
            Ok(())
        }
    }
}

/// The formats, by how they read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZ,
    Rar,
    Tar(Packing),
}

/// What a tar is compressed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packing {
    Plain,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
}

impl Format {
    /// What `head`, a file's first bytes, begins. Without a known beginning
    /// it's a tar, which has none, unless `extension` says otherwise: a
    /// self-extracting archive begins with a program.
    fn of(head: &[u8], extension: &str) -> Self {
        let known: [(&[u8], Self); 10] = [
            (b"PK\x03\x04", Self::Zip),
            // With nothing in it, and one part of several.
            (b"PK\x05\x06", Self::Zip),
            (b"PK\x07\x08", Self::Zip),
            (b"7z\xbc\xaf\x27\x1c", Self::SevenZ),
            (b"Rar!\x1a\x07", Self::Rar),
            // RAR before 1.5.
            (b"RE~^", Self::Rar),
            (b"\x1f\x8b", Self::Tar(Packing::Gzip)),
            (b"BZh", Self::Tar(Packing::Bzip2)),
            (b"\xfd7zXZ\0", Self::Tar(Packing::Xz)),
            (b"\x28\xb5\x2f\xfd", Self::Tar(Packing::Zstd)),
        ];
        let begun = known.into_iter().find(|(magic, _)| head.starts_with(magic));
        match (begun, extension) {
            (Some((_, format)), _) => format,
            (None, "zip") => Self::Zip,
            (None, "7z") => Self::SevenZ,
            (None, "rar") => Self::Rar,
            (None, _) => Self::Tar(Packing::Plain),
        }
    }
}

/// Extracts `archive` into `into`, a folder it makes. An archive with a
/// password is tried with each of `passwords`. When it fails, `into` is gone
/// again.
pub fn extract(
    archive: &Path,
    into: &Path,
    passwords: &[String],
    job: &Job,
) -> Result<(), Failure> {
    let attempt = |password: Option<&str>| {
        fs::DirBuilder::new()
            .mode(0o777)
            .create(into)
            .map_err(|error| {
                Failure::Said(format!("Can't make {}: {}", name(into), reason(&error)))
            })?;
        let begun = Unfinished(into);
        read::read(archive, into, password, job)?;
        begun.keep();
        Ok(())
    };
    let mut done = attempt(None);
    for password in passwords {
        if done != Err(Failure::Locked) {
            break;
        }
        done = attempt(Some(password));
    }
    done
}

/// A file or a folder being written, which goes again unless it's kept, even
/// when a library panics on what it reads.
struct Unfinished<'a>(&'a Path);

impl Unfinished<'_> {
    fn keep(self) {
        std::mem::forget(self);
    }
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        remove(self.0);
    }
}

/// Removes a file, or a folder and what's in it, if it's there.
pub fn remove(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => remove_tree(path),
        Ok(_) => {
            if let Err(error) = fs::remove_file(path) {
                tracing::warn!(path = %path.display(), %error, "can't remove a file");
            }
        }
        Err(_) => {}
    }
}

/// Removes a folder and what's in it, folders an archive made read-only
/// included. What can't go stays, and the log says so.
fn remove_tree(folder: &Path) {
    fn open_up(folder: &Path) {
        let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            // Not through links: this looks at the entry itself.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                open_up(&entry.path());
            }
        }
    }
    let mut removed = fs::remove_dir_all(folder);
    if removed
        .as_ref()
        .is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
    {
        open_up(folder);
        removed = fs::remove_dir_all(folder);
    }
    if let Err(error) = removed
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(path = %folder.display(), %error, "can't remove a folder");
    }
}

/// What stops an extraction or a packing, before it's put in words.
#[derive(Debug)]
enum Fault {
    /// It doesn't decode: cut short, damaged, or not that format at all.
    Damaged(String),
    /// It uses something the reader here doesn't have.
    Unsupported(String),
    Locked,
    /// Anything else, in words.
    Said(String),
}

/// How far a job is through the bytes it goes through, and the file that
/// couldn't be read. Decoders wrap a reader's errors in their own, so what
/// the disk said is kept here.
struct Tally {
    job: Job,
    total: u64,
    done: AtomicU64,
    /// The last two-hundredth reported.
    said: AtomicU64,
    unreadable: Mutex<Option<String>>,
}

impl Tally {
    /// Reported in steps this small.
    const STEPS: u64 = 200;

    fn new(job: &Job, total: u64) -> Arc<Self> {
        Arc::new(Self {
            job: job.clone(),
            total: total.max(1),
            done: AtomicU64::new(0),
            said: AtomicU64::new(0),
            unreadable: Mutex::new(None),
        })
    }

    fn add(&self, bytes: usize) {
        self.reached(self.done.fetch_add(bytes as u64, Ordering::Relaxed) + bytes as u64);
    }

    fn reached(&self, done: u64) {
        // Wide enough for any size times the steps.
        let step = u128::from(done.min(self.total)) * u128::from(Self::STEPS);
        let step = (step / u128::from(self.total)) as u64;
        if self.said.fetch_max(step, Ordering::Relaxed) < step {
            (self.job.report)(step as f64 / Self::STEPS as f64);
        }
    }

    fn unreadable(&self, path: &Path, error: &io::Error) {
        self.unreadable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| format!("Can't read {}: {}", name(path), reason(error)));
    }

    /// What to say about `fault`, met while working on `path`.
    fn settle(&self, fault: Fault, path: &Path) -> Failure {
        if self.job.stopped() {
            return Failure::Stopped;
        }
        let unreadable = self
            .unreadable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(said) = unreadable {
            return Failure::Said(said);
        }
        match fault {
            Fault::Locked => Failure::Locked,
            Fault::Said(said) => Failure::Said(said),
            Fault::Damaged(detail) => {
                tracing::debug!(path = %path.display(), detail, "an archive doesn't read");
                Failure::Said(format!("{} is damaged or incomplete", name(path)))
            }
            Fault::Unsupported(detail) => {
                Failure::Said(format!("Mochi can't read {}: {detail}", name(path)))
            }
        }
    }
}

/// A file being read: buffered, counted, and failing once the job is told
/// to stop. Seeking inside the buffer keeps it, so an archive's headers,
/// next to its files, aren't read from the disk twice.
struct Meter {
    file: File,
    path: PathBuf,
    tally: Arc<Tally>,
    length: u64,
    at: u64,
    buffer: Vec<u8>,
    /// Where in the file `buffer` begins.
    start: u64,
}

impl Meter {
    const BUFFER: usize = 64 * 1024;

    fn open(path: &Path, tally: &Arc<Tally>) -> Result<Self, Fault> {
        let opened = File::open(path).and_then(|file| Ok((file.metadata()?.len(), file)));
        let (length, file) = opened.map_err(|error| {
            Fault::Said(format!("Can't read {}: {}", name(path), reason(&error)))
        })?;
        Ok(Self {
            file,
            path: path.to_owned(),
            tally: Arc::clone(tally),
            length,
            at: 0,
            buffer: Vec::new(),
            start: 0,
        })
    }
}

impl Read for Meter {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.tally.job.go_on()?;
        let inside = self
            .at
            .checked_sub(self.start)
            .and_then(|at| usize::try_from(at).ok())
            .filter(|at| *at < self.buffer.len());
        let from = match inside {
            Some(from) => from,
            None => {
                self.buffer.resize(Self::BUFFER, 0);
                let read = loop {
                    match self.file.read_at(&mut self.buffer, self.at) {
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        read => break read,
                    }
                };
                let read = read.inspect_err(|error| {
                    self.buffer.clear();
                    self.tally.unreadable(&self.path, error);
                })?;
                self.buffer.truncate(read);
                self.start = self.at;
                self.tally.add(read);
                0
            }
        };
        let count = out.len().min(self.buffer.len() - from);
        out[..count].copy_from_slice(&self.buffer[from..from + count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Meter {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// An error from the disk, in words: "permission denied".
fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "the disk is full".to_owned(),
        _ => {
            let said = error.to_string();
            let said = said.split(" (os error").next().unwrap_or_default();
            let mut letters = said.chars();
            letters
                .next()
                .map(|first| first.to_lowercase().chain(letters).collect())
                .unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests;
