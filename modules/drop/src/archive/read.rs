//! Reads each format into a [`Folder`]. RAR's reader writes the files
//! itself, with the same care about where they land.

use std::cell::Cell;
use std::io::{self, BufRead as _, BufReader, Read};
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sevenz_rust2::Password;

use super::folder::{Details, Folder, slashes};
use super::{Failure, Fault, Format, Job, Meter, Packing, Tally, local, reason};

/// A file's kind, in the bits of a Unix mode above its permissions.
const KIND: u32 = 0o170_000;
const LINK: u32 = 0o120_000;
/// The longest a link's target gets.
const TARGET: u64 = 4096;

/// Reads `archive` into `into`, which is there and empty.
pub fn read(archive: &Path, into: &Path, password: Option<&str>, job: &Job) -> Result<(), Failure> {
    let size = std::fs::metadata(archive).map_or(0, |found| found.len());
    let tally = Tally::new(job, size);
    let result = Meter::open(archive, &tally).and_then(|source| {
        let mut head = [0; 8];
        let count = source.file.read_at(&mut head, 0).unwrap_or(0);
        if count == 0 {
            return Err(Fault::Damaged("nothing in it".to_owned()));
        }
        let extension = archive
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let mut folder = Folder::new(into, job);
        match Format::of(&head[..count], &extension) {
            Format::Zip => zip(source, &mut folder, password)?,
            Format::SevenZ => seven_z(source, &mut folder, password)?,
            Format::Tar(packing) => tar(source, packing, &mut folder)?,
            Format::Rar => return rar(archive, into, password, job),
        }
        folder.finish()
    });
    result.map_err(|fault| tally.settle(fault, archive))
}

/// Whether a password turned out right: once a file came out whole with it,
/// what fails after is damage. Before that, it's the password.
#[derive(Default)]
struct Proof(Cell<bool>);

impl Proof {
    /// What `fault` is, for a file with a password.
    fn weigh(&self, fault: Fault) -> Fault {
        match fault {
            Fault::Damaged(_) if !self.0.get() => Fault::Locked,
            fault => fault,
        }
    }
}

fn zip(source: Meter, folder: &mut Folder<'_>, password: Option<&str>) -> Result<(), Fault> {
    use zip::extra_fields::ExtraField;

    let mut archive = zip::ZipArchive::new(source).map_err(zip_fault)?;
    let mut spans = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let entry = archive.by_index_data(index).map_err(zip_fault)?;
        if entry.encrypted() && password.is_none() {
            return Err(Fault::Locked);
        }
        spans.push((entry.header_start(), entry.compressed_size()));
    }
    // Files that share their bytes make a small archive fill a disk; no
    // program writes that by accident.
    spans.sort_unstable();
    if spans
        .windows(2)
        .any(|pair| pair[0].0.saturating_add(pair[0].1) > pair[1].0)
    {
        return Err(Fault::Damaged("its files overlap".to_owned()));
    }
    let proof = Proof::default();
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(zip_fault)?;
        let raw = entry.name_raw();
        let name = if std::str::from_utf8(raw).is_ok() {
            slashes(raw)
        } else {
            // From before names were UTF-8.
            match entry.name() {
                Ok(name) => slashes(name.as_bytes()),
                Err(_) => slashes(raw),
            }
        };
        // To the second, and with no zone to guess, where it's recorded.
        let exact = entry.extra_data_fields().find_map(|field| match field {
            ExtraField::ExtendedTimestamp(times) => times
                .mod_time()
                .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds.into())),
            ExtraField::Ntfs(times) => windows_time(times.mtime()),
            _ => None,
        });
        let details = Details {
            mode: entry.unix_mode(),
            modified: exact.or_else(|| entry.last_modified().and_then(local::from_zip)),
        };
        if entry.is_dir() || name.ends_with(b"/") {
            folder.folder(&name, details)?;
            continue;
        }
        let (is_link, locked, size) = (entry.is_symlink(), entry.encrypted(), entry.size());
        drop(entry);
        let weigh = |fault| if locked { proof.weigh(fault) } else { fault };
        let mut file = match password {
            Some(password) if locked => archive.by_index_decrypt(index, password.as_bytes()),
            _ => archive.by_index(index),
        }
        .map_err(|error| weigh(zip_fault(error)))?;
        if is_link {
            let target = target(&mut file).map_err(weigh)?;
            folder.link(&name, &target);
        } else {
            folder.file(&name, &mut file, details).map_err(weigh)?;
        }
        if locked && size > 0 {
            proof.0.set(true);
        }
    }
    Ok(())
}

fn zip_fault(error: zip::result::ZipError) -> Fault {
    use zip::result::ZipError;

    match error {
        ZipError::InvalidPassword | ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => {
            Fault::Locked
        }
        ZipError::UnsupportedArchive(what) => Fault::Unsupported(what.to_lowercase()),
        ZipError::CompressionMethodNotSupported(method) => Fault::Unsupported(format!(
            "it's compressed in a way it doesn't know ({method})"
        )),
        error => Fault::Damaged(error.to_string()),
    }
}

fn seven_z(source: Meter, folder: &mut Folder<'_>, password: Option<&str>) -> Result<(), Fault> {
    let proof = Proof::default();
    // With its names encrypted too, a wrong password already fails here.
    let weigh = |fault| match password {
        Some(_) => proof.weigh(fault),
        None => fault,
    };
    let mut archive = sevenz_rust2::ArchiveReader::new(
        source,
        password.map_or_else(Password::empty, Password::from),
    )
    .map_err(|error| weigh(seven_z_fault(&error)))?;
    let locked =
        (0..archive.archive().files.len()).any(|index| archive.archive().is_file_encrypted(index));
    if locked && password.is_none() {
        return Err(Fault::Locked);
    }
    // The reader only passes its own errors on.
    let mut fault = None;
    let read = archive.for_each_entries(|entry, from| {
        // Marks a file as removed, in an archive that updates another.
        if entry.is_anti_item() {
            return Ok(true);
        }
        let name = slashes(entry.name().as_bytes());
        // 7-Zip keeps the Unix mode in the attributes' upper half, and says
        // so with this bit.
        let mode = (entry.has_windows_attributes && entry.windows_attributes() & 0x8000 != 0)
            .then(|| entry.windows_attributes() >> 16);
        let details = Details {
            mode,
            modified: entry
                .has_last_modified_date
                .then(|| windows_time(entry.last_modified_date().into()))
                .flatten(),
        };
        let done = if entry.is_directory() {
            folder.folder(&name, details)
        } else if mode.is_some_and(|mode| mode & KIND == LINK) {
            target(from).map(|target| folder.link(&name, &target))
        } else {
            folder.file(&name, from, details)
        };
        match done {
            Ok(()) => {
                if locked && entry.has_crc && entry.size() > 0 {
                    proof.0.set(true);
                }
                Ok(true)
            }
            Err(met) => {
                fault = Some(met);
                Err(io::Error::other("stopped").into())
            }
        }
    });
    match (read, fault) {
        (Ok(()), None) => Ok(()),
        (_, Some(fault)) => Err(weigh(fault)),
        (Err(error), None) => Err(weigh(seven_z_fault(&error))),
    }
}

fn seven_z_fault(error: &sevenz_rust2::Error) -> Fault {
    use sevenz_rust2::Error;

    match error {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Fault::Locked,
        Error::UnsupportedCompressionMethod(method) => Fault::Unsupported(format!(
            "it's compressed in a way it doesn't know ({method})"
        )),
        Error::Unsupported(what) => Fault::Unsupported(what.to_lowercase()),
        Error::ExternalUnsupported | Error::UnsupportedVersion { .. } => {
            Fault::Unsupported("it's a 7z of a kind it doesn't know".to_owned())
        }
        error => Fault::Damaged(error.to_string()),
    }
}

fn tar(source: Meter, packing: Packing, folder: &mut Folder<'_>) -> Result<(), Fault> {
    let from: Box<dyn Read> = match packing {
        Packing::Plain => Box::new(source),
        Packing::Gzip => Box::new(Gunzip::new(source)),
        Packing::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(source)),
        Packing::Xz => Box::new(lzma_rust2::XzReader::new(source, true)),
        Packing::Zstd => {
            let mut decoder = zstd::Decoder::new(source).map_err(damaged)?;
            // As far back as `zstd --ultra --long=31` looks.
            decoder.window_log_max(31).map_err(damaged)?;
            Box::new(decoder)
        }
    };
    let mut archive = tar::Archive::new(from);
    for entry in archive.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        let header = entry.header();
        let kind = header.entry_type();
        let details = Details {
            mode: header.mode().ok(),
            modified: header
                .mtime()
                .ok()
                .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds))),
        };
        let name = entry.path_bytes().into_owned();
        // Before there were entries for folders, a `/` said it's one.
        if kind.is_dir() || (kind.is_file() && name.ends_with(b"/")) {
            folder.folder(&name, details)?;
        } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
            folder.file(&name, &mut entry, details)?;
        } else if kind.is_symlink() || kind.is_hard_link() {
            let target = entry
                .link_name_bytes()
                .ok_or_else(|| Fault::Damaged("a link leads nowhere".to_owned()))?;
            if kind.is_symlink() {
                folder.link(&name, &target);
            } else {
                folder.same(&name, &target)?;
            }
        }
        // Devices and pipes stay out: they aren't files to keep.
    }
    // To the end, where the compressed ones keep their checksum.
    io::copy(&mut archive.into_inner(), &mut io::sink())
        .map(drop)
        .map_err(damaged)
}

/// Reads gzip, one part after another, and stops at what isn't one: tapes
/// and some servers pad a file with zeros, and `gzip` reads past them too.
struct Gunzip {
    part: Option<flate2::bufread::GzDecoder<BufReader<Meter>>>,
}

impl Gunzip {
    fn new(source: Meter) -> Self {
        Self {
            part: Some(flate2::bufread::GzDecoder::new(BufReader::new(source))),
        }
    }
}

impl Read for Gunzip {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while let Some(part) = &mut self.part {
            let count = part.read(out)?;
            if count > 0 || out.is_empty() {
                return Ok(count);
            }
            let Some(part) = self.part.take() else { break };
            let mut rest = part.into_inner();
            if rest.fill_buf()?.starts_with(&[0x1f]) {
                self.part = Some(flate2::bufread::GzDecoder::new(rest));
            }
        }
        Ok(0)
    }
}

fn rar(archive: &Path, into: &Path, password: Option<&str>, job: &Job) -> Result<(), Fault> {
    let cancelled = rars::ReadCancellation::from(Arc::clone(&job.stop));
    let options = rars::ArchiveReadOptions::with_optional_password(password.map(str::as_bytes))
        .with_cancellation(&cancelled);
    // The parts first, to know how much there is to read.
    let mut paths = vec![archive.to_owned()];
    let quiet = Tally::new(&Job::new(Arc::clone(&job.stop), |_| {}), 1);
    let mut last = part(archive, &quiet, options)?;
    if last.is_first_volume() == Some(false) {
        return Err(Fault::Said(format!(
            "{} is one part of an archive: drop its first",
            super::name(archive)
        )));
    }
    let first = last.clone();
    while let Some(next) = match last.has_next_volume() {
        Some(false) => None,
        _ => first.volume_path(archive, paths.len()),
    } {
        if !next.exists() {
            // Some don't say whether one follows.
            if last.has_next_volume().is_none() {
                break;
            }
            return Err(Fault::Said(format!(
                "{} is missing, and the archive goes on in it",
                super::name(&next)
            )));
        }
        last = part(&next, &quiet, options)?;
        paths.push(next);
    }
    let total = paths
        .iter()
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|found| found.len())
        .sum();
    let tally = Tally::new(job, total);
    let parts = paths
        .iter()
        .map(|path| part(path, &tally, options))
        .collect::<Result<Vec<_>, _>>()?;
    if password.is_none()
        && parts
            .iter()
            .flat_map(|part| part.members())
            .any(|member| member.meta.is_encrypted)
    {
        return Err(Fault::Locked);
    }
    // Links as stored, like the other formats': the reader never writes
    // through one.
    let options = rars::ExtractDirOptions::new()
        .with_read_options(options)
        .with_overwrite(rars::OverwritePolicy::Always)
        .with_symlinks(rars::SymlinkPolicy::All);
    match parts.as_slice() {
        [only] => only.extract_to_dir(into, &options),
        parts => rars::extract_volumes_to_dir(parts, into, &options),
    }
    .map(drop)
    .map_err(|error| rar_fault(&error))
}

/// Opens one part of a RAR.
fn part(
    path: &Path,
    tally: &Arc<Tally>,
    options: rars::ArchiveReadOptions<'_>,
) -> Result<rars::Archive, Fault> {
    rars::ArchiveReader::read_reader_with_options(Meter::open(path, tally)?, options)
        .map_err(|error| rar_fault(&error))
}

fn rar_fault(error: &rars::Error) -> Fault {
    use rars::ErrorKind;

    match error.kind() {
        ErrorKind::PasswordRequired | ErrorKind::BadPassword => Fault::Locked,
        ErrorKind::UnsupportedFormat | ErrorKind::UnsupportedFeature | ErrorKind::ResourceLimit => {
            Fault::Unsupported(error.root_cause().to_string())
        }
        ErrorKind::Io => match error.root_cause() {
            // Cut short, it ends in the middle of something.
            rars::Error::Io(cause) if cause.kind != io::ErrorKind::UnexpectedEof => {
                let said = match cause.source().downcast_ref() {
                    Some(cause) => reason(cause),
                    None => cause.message.clone(),
                };
                Fault::Said(format!("Can't extract it: {said}"))
            }
            cause => Fault::Damaged(cause.to_string()),
        },
        _ => Fault::Damaged(error.to_string()),
    }
}

fn damaged(error: io::Error) -> Fault {
    Fault::Damaged(error.to_string())
}

/// Where a link leads, kept as a file's content.
fn target(from: &mut dyn Read) -> Result<Vec<u8>, Fault> {
    let mut target = Vec::new();
    from.take(TARGET)
        .read_to_end(&mut target)
        .map_err(damaged)?;
    Ok(target)
}

/// A moment in Windows' count: tenths of a microsecond since 1601. None for
/// 0, which is no time, and before 1970.
fn windows_time(ticks: u64) -> Option<SystemTime> {
    const TO_1970: u64 = 11_644_473_600;
    let seconds = (ticks / 10_000_000).checked_sub(TO_1970)?;
    let nanos = u32::try_from(ticks % 10_000_000).ok()? * 100;
    UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
}
