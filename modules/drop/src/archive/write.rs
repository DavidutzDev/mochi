//! Packs files and folders into a new archive, in the format its name says.

use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::num::NonZeroU64;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sevenz_rust2::encoder_options::Lzma2Options;
use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, NtTime};
use zip::write::{ExtendedFileOptions, FileOptions};

use super::{Failure, Fault, Job, Tally, Unfinished, local, name, reason};

/// At most this many threads compress: each takes about 100 MB.
const THREADS: usize = 8;

/// Packs `inputs` into `output`, a file it makes, under their own names; or,
/// `inside`, what the folders hold rather than the folders. When it fails,
/// `output` is gone again.
pub fn pack(inputs: &[PathBuf], inside: bool, output: &Path, job: &Job) -> Result<(), Failure> {
    let mut tally = Tally::new(job, 0);
    let packed = gather(inputs, inside, job).and_then(|items| {
        tally = Tally::new(job, items.iter().map(Item::weight).sum());
        let file = File::create_new(output).map_err(|error| unwritable(output, &error))?;
        let begun = Unfinished(output);
        write(&items, file, output, &tally)?;
        begun.keep();
        Ok(())
    });
    packed.map_err(|fault| tally.settle(fault, output))
}

fn unwritable(output: &Path, error: &io::Error) -> Fault {
    Fault::Said(format!("Can't write {}: {}", name(output), reason(error)))
}

fn write(items: &[Item], file: File, output: &Path, tally: &Arc<Tally>) -> Result<(), Fault> {
    let extension = output
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let failed = |error: io::Error| unwritable(output, &error);
    match extension.as_str() {
        "zip" => zip(items, file, tally).map_err(failed),
        "7z" => {
            let file = Gate::new(file, tally);
            let written = watched(tally, |count| seven_z(items, file, tally, count));
            written.map_err(|error| match error {
                sevenz_rust2::Error::Io(error, _) => failed(error),
                error => failed(io::Error::other(error.to_string())),
            })
        }
        _ => tar(
            items,
            &extension,
            BufWriter::with_capacity(128 * 1024, Gate::new(file, tally)),
            tally,
        )
        .map_err(failed),
    }
}

/// A file, a folder or a link to pack.
struct Item {
    /// Where it is.
    path: PathBuf,
    /// Its name in the archive, with `/` between folders and none at the end.
    name: Vec<u8>,
    kind: Kind,
    size: u64,
    /// Its permissions, without its kind.
    mode: u32,
    owner: (u32, u32),
    modified: Option<SystemTime>,
}

#[derive(PartialEq, Eq)]
enum Kind {
    File,
    Folder,
    Link(Vec<u8>),
}

impl Item {
    /// What's at `path`, a link itself when it's one. None for what isn't a
    /// file to keep: a socket, a pipe, a device.
    fn at(path: PathBuf, name: Vec<u8>, found: &fs::Metadata) -> io::Result<Option<Self>> {
        let kind = found.file_type();
        let kind = if kind.is_dir() {
            Kind::Folder
        } else if kind.is_symlink() {
            Kind::Link(fs::read_link(&path)?.into_os_string().into_vec())
        } else if kind.is_socket()
            || kind.is_fifo()
            || kind.is_char_device()
            || kind.is_block_device()
        {
            return Ok(None);
        } else {
            Kind::File
        };
        Ok(Some(Self {
            size: if kind == Kind::File { found.len() } else { 0 },
            kind,
            mode: found.permissions().mode() & 0o7777,
            owner: (found.uid(), found.gid()),
            modified: found.modified().ok(),
            path,
            name,
        }))
    }

    /// Its share of the work: what's in it, and its header, which counts
    /// when there are many small files.
    fn weight(&self) -> u64 {
        self.size.next_multiple_of(512).saturating_add(512)
    }

    /// ZIP and 7z keep names as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.name).into_owned()
    }

    fn open(&self, tally: &Arc<Tally>) -> io::Result<Feed> {
        let file = File::open(&self.path).inspect_err(|e| tally.unreadable(&self.path, e))?;
        Ok(Feed {
            from: Source::File(file),
            path: self.path.clone(),
            left: self.size,
            tally: Arc::clone(tally),
            counts: true,
        })
    }
}

/// Everything to pack: each input, and all that's in the folders, in the
/// order of their names.
fn gather(inputs: &[PathBuf], inside: bool, job: &Job) -> Result<Vec<Item>, Fault> {
    let unreadable = |path: &Path, error: io::Error| {
        Fault::Said(format!("Can't read {}: {}", name(path), reason(&error)))
    };
    let mut items: Vec<Item> = Vec::new();
    // The last first: they come off the end.
    let mut left: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let within = |folder: &Path, prefix: &[u8]| -> io::Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let mut name = prefix.to_vec();
            if !name.is_empty() {
                name.push(b'/');
            }
            name.extend_from_slice(entry.file_name().as_bytes());
            found.push((entry.path(), name));
        }
        found.sort_by(|(_, a), (_, b)| b.cmp(a));
        Ok(found)
    };
    for input in inputs {
        let mut roots = if inside {
            within(input, b"").map_err(|error| unreadable(input, error))?
        } else {
            // From two folders, two can have the same name.
            let own = input.file_name().unwrap_or_default().as_bytes();
            let taken = |name: &[u8]| items.iter().any(|item| item.name == name);
            let free = (1..)
                .map(|number| numbered(own, number))
                .find(|name| !taken(name));
            vec![(input.clone(), free.unwrap_or_default())]
        };
        left.append(&mut roots);
        let mut top = !inside;
        while let Some((path, name)) = left.pop() {
            job.go_on().map_err(|e| Fault::Said(e.to_string()))?;
            // What was dropped is meant, not that it's a link to it.
            let found = if std::mem::take(&mut top) {
                fs::metadata(&path)
            } else {
                fs::symlink_metadata(&path)
            };
            let item = found
                .and_then(|found| Item::at(path.clone(), name.clone(), &found))
                .map_err(|error| unreadable(&path, error))?;
            let Some(item) = item else { continue };
            if item.kind == Kind::Folder {
                left.extend(within(&path, &name).map_err(|error| unreadable(&path, error))?);
            }
            items.push(item);
        }
    }
    Ok(items)
}

/// `name`, or with a number before its extension: `notes 2.txt`.
fn numbered(name: &[u8], number: usize) -> Vec<u8> {
    if number == 1 {
        return name.to_vec();
    }
    let at = name
        .iter()
        .rposition(|byte| *byte == b'.')
        .filter(|at| *at > 0)
        .unwrap_or(name.len());
    [&name[..at], format!(" {number}").as_bytes(), &name[at..]].concat()
}

/// A file's content on its way into an archive: failing once told to stop,
/// and exactly as long as the archive was told it is.
struct Feed {
    from: Source,
    path: PathBuf,
    left: u64,
    tally: Arc<Tally>,
    /// Reading is how far it is. A compressor with several threads reads
    /// far ahead of what it has done, and [`watched`] counts for it.
    counts: bool,
}

enum Source {
    File(File),
    /// Opened once its turn comes: a folder can hold more files than may be
    /// open at once.
    Closed,
    /// A link's target.
    Bytes(io::Cursor<Vec<u8>>),
}

impl Read for Feed {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.tally.job.go_on()?;
        if self.left == 0 || out.is_empty() {
            self.from = Source::Bytes(io::Cursor::default());
            return Ok(0);
        }
        if matches!(self.from, Source::Closed) {
            let file = File::open(&self.path);
            self.from =
                Source::File(file.inspect_err(|error| self.tally.unreadable(&self.path, error))?);
        }
        let most = usize::try_from(self.left)
            .unwrap_or(usize::MAX)
            .min(out.len());
        let count = match &mut self.from {
            Source::File(file) => file.read(&mut out[..most]).inspect_err(|error| {
                if error.kind() != io::ErrorKind::Interrupted {
                    self.tally.unreadable(&self.path, error);
                }
            })?,
            Source::Bytes(bytes) => bytes.read(&mut out[..most])?,
            Source::Closed => 0,
        };
        if count == 0 {
            let error = io::Error::other("it changed meanwhile");
            self.tally.unreadable(&self.path, &error);
            return Err(error);
        }
        self.left -= count as u64;
        if self.counts {
            // With its header, at its end.
            let header = if self.left == 0 { 512 } else { 0 };
            self.tally.add(count + header);
        }
        Ok(count)
    }
}

/// The archive being written, failing once told to stop: a compressor still
/// has work once everything is read.
struct Gate {
    file: File,
    tally: Arc<Tally>,
}

impl Gate {
    fn new(file: File, tally: &Arc<Tally>) -> Self {
        Self {
            file,
            tally: Arc::clone(tally),
        }
    }
}

impl Write for Gate {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.tally.job.go_on()?;
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Gate {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// Half the processor, so the desktop stays quick meanwhile.
fn threads() -> usize {
    let there = std::thread::available_parallelism().map_or(1, usize::from);
    (there / 2).clamp(1, THREADS)
}

/// Runs `work`, a compressor with several threads, and reports what it has
/// done from the count it's given to keep.
fn watched<T>(tally: &Tally, work: impl FnOnce(Arc<AtomicU64>) -> T) -> T {
    struct Done<'a>(&'a AtomicBool, std::thread::Thread);
    // Dropped if `work` panics too, or the thread below would never end.
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
            self.1.unpark();
        }
    }
    let (count, done) = (Arc::new(AtomicU64::new(0)), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let watcher = scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                tally.reached(count.load(Ordering::Relaxed));
                std::thread::park_timeout(Duration::from_millis(200));
            }
        });
        let _done = Done(&done, watcher.thread().clone());
        work(Arc::clone(&count))
    })
}

fn zip(items: &[Item], file: File, tally: &Arc<Tally>) -> io::Result<()> {
    let mut archive =
        zip::ZipWriter::new(BufWriter::with_capacity(128 * 1024, file)).set_auto_large_file();
    for item in items {
        let mut options = FileOptions::<ExtendedFileOptions>::default().unix_permissions(item.mode);
        if let Some(modified) = item.modified {
            if let Some(time) = local::to_zip(modified) {
                options = options.last_modified_time(time);
            }
            // In its own field too, with no zone to guess.
            let seconds = modified.duration_since(UNIX_EPOCH).ok();
            if let Some(seconds) = seconds.and_then(|since| u32::try_from(since.as_secs()).ok()) {
                options = options.with_extended_timestamp(Some(seconds), None, None)?;
            }
        }
        match &item.kind {
            Kind::Folder => archive.add_directory(item.text(), options)?,
            Kind::Link(target) => {
                archive.add_symlink(item.text(), String::from_utf8_lossy(target), options)?;
            }
            Kind::File => {
                let mut from = item.open(tally)?;
                archive.start_file(item.text(), options)?;
                io::copy(&mut from, &mut archive)?;
            }
        }
    }
    archive.finish()?.into_inner()?.flush()
}

fn seven_z(
    items: &[Item],
    file: Gate,
    tally: &Arc<Tally>,
    count: Arc<AtomicU64>,
) -> Result<(), sevenz_rust2::Error> {
    let mut archive = ArchiveWriter::new(BufWriter::with_capacity(128 * 1024, file))?;
    let mut options = Lzma2Options::from_level_mt(6, threads() as u32, 32 * 1024 * 1024);
    options.set_cancellation(Arc::clone(&tally.job.stop));
    options.set_progress(count);
    archive.set_content_methods(vec![
        EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(options.into()),
    ]);
    // Every file in one block, for what they have in common.
    let (mut entries, mut feeds) = (Vec::new(), Vec::new());
    for item in items {
        let mut entry = match item.kind {
            Kind::Folder => ArchiveEntry::new_directory(&item.text()),
            _ => ArchiveEntry::new_file(&item.text()),
        };
        if let Some(modified) = item.modified.and_then(|time| NtTime::try_from(time).ok()) {
            entry.has_last_modified_date = true;
            entry.last_modified_date = modified;
        }
        // As 7-Zip does on Unix: the mode in the upper half, and a bit that
        // says so next to what Windows knows, a folder or a file.
        let (kind, windows) = match item.kind {
            Kind::File => (0o100_000, 0x20),
            Kind::Folder => (0o040_000, 0x10),
            Kind::Link(_) => (0o120_000, 0x20),
        };
        entry.has_windows_attributes = true;
        entry.windows_attributes = (kind | item.mode) << 16 | 0x8000 | windows;
        let (from, left) = match &item.kind {
            Kind::File if item.size > 0 => (Source::Closed, item.size),
            Kind::Link(target) => (
                Source::Bytes(io::Cursor::new(target.clone())),
                target.len() as u64,
            ),
            // With nothing in it, an entry is only its name.
            _ => {
                archive.push_archive_entry::<&[u8]>(entry, None)?;
                continue;
            }
        };
        entries.push(entry);
        feeds.push(
            Feed {
                from,
                path: item.path.clone(),
                left,
                tally: Arc::clone(tally),
                counts: false,
            }
            .into(),
        );
    }
    if !entries.is_empty() {
        archive.push_archive_entries(entries, feeds)?;
    }
    archive.finish()?.into_inner().map_err(|e| e.into_error())?;
    Ok(())
}

fn tar(
    items: &[Item],
    extension: &str,
    out: BufWriter<Gate>,
    tally: &Arc<Tally>,
) -> io::Result<()> {
    let mut out = match extension {
        "gz" => {
            let out = flate2::write::GzEncoder::new(out, flate2::Compression::new(6));
            tar_into(items, out, tally, true)?.finish()?
        }
        "xz" => {
            let mut options = lzma_rust2::XzOptions::with_preset(6);
            // Blocks three dictionaries long, as `xz` cuts them, so several
            // threads have something to do.
            options.set_block_size(NonZeroU64::new(24 * 1024 * 1024));
            let mut out = lzma_rust2::XzWriterMt::new(out, options, threads() as u32)?;
            // A block takes seconds: it's told to stop in the middle of one.
            out.set_cancellation(Arc::clone(&tally.job.stop))?;
            watched(tally, |count| {
                out.set_progress(count)?;
                tar_into(items, out, tally, false)?.finish()
            })?
        }
        "zst" => {
            let mut out = zstd::Encoder::new(out, 3)?;
            out.include_checksum(true)?;
            tar_into(items, out, tally, true)?.finish()?
        }
        _ => tar_into(items, out, tally, true)?,
    };
    out.flush()
}

/// Writes `items` as a tar into `out`, and gives `out` back.
fn tar_into<W: Write>(items: &[Item], out: W, tally: &Arc<Tally>, counts: bool) -> io::Result<W> {
    let mut archive = tar::Builder::new(out);
    for item in items {
        let mut header = tar::Header::new_gnu();
        header.set_mode(item.mode);
        header.set_uid(item.owner.0.into());
        header.set_gid(item.owner.1.into());
        let since = item
            .modified
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        header.set_mtime(since.map_or(0, |since| since.as_secs()));
        header.set_size(item.size);
        let name = Path::new(std::ffi::OsStr::from_bytes(&item.name));
        match &item.kind {
            Kind::File => {
                header.set_entry_type(tar::EntryType::Regular);
                let mut from = item.open(tally)?;
                from.counts = counts;
                archive.append_data(&mut header, name, from)?;
            }
            Kind::Folder => {
                header.set_entry_type(tar::EntryType::Directory);
                archive.append_data(&mut header, name.join(""), io::empty())?;
            }
            Kind::Link(target) => {
                header.set_entry_type(tar::EntryType::Symlink);
                let target = std::ffi::OsStr::from_bytes(target);
                archive.append_link(&mut header, name, target)?;
            }
        }
    }
    archive.into_inner()
}
