use std::collections::BTreeMap;
use std::fs::FileTimes;
use std::io::{Cursor, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _, symlink};
use std::time::{Duration, UNIX_EPOCH};

use super::*;

/// Every format it writes.
const WRITES: [&str; 6] = ["zip", "7z", "tar", "tar.gz", "tar.xz", "tar.zst"];

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mochi-archive-{name}-{}", std::process::id()));
    remove_tree(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn job() -> Job {
    Job::new(Arc::default(), |_| {})
}

fn open(archive: &Path, into: &Path, passwords: &[&str]) -> Result<(), Failure> {
    let passwords: Vec<String> = passwords.iter().map(|text| (*text).to_owned()).collect();
    extract(archive, into, &passwords, &job())
}

/// What's in a folder: each name, with its mode, its time and its content.
fn look(folder: &Path) -> BTreeMap<String, String> {
    fn walk(folder: &Path, root: &Path, found: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let about = fs::symlink_metadata(&path).unwrap();
            let what = if about.is_symlink() {
                format!("leads to {}", fs::read_link(&path).unwrap().display())
            } else {
                let content = if about.is_dir() {
                    walk(&path, root, found);
                    "a folder".to_owned()
                } else {
                    let bytes = fs::read(&path).unwrap();
                    format!("{} bytes, {:x}", bytes.len(), crc(&bytes))
                };
                format!("{content}, {:o}, {}", about.mode() & 0o777, about.mtime())
            };
            let name = path.strip_prefix(root).unwrap();
            found.insert(name.display().to_string(), what);
        }
    }
    let mut found = BTreeMap::new();
    walk(folder, folder, &mut found);
    found
}

fn crc(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// A folder with what archives get wrong: nothing in it, a long name, an
/// accent, links, permissions, old times.
fn sample(root: &Path) -> PathBuf {
    let folder = root.join("things");
    fs::create_dir_all(folder.join("deep/er")).unwrap();
    fs::create_dir_all(folder.join("empty")).unwrap();
    let mut noise = 7_u32;
    let random: Vec<u8> = (0..300_000)
        .map(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 24) as u8
        })
        .collect();
    let long = format!("deep/er/{}.txt", "n".repeat(150));
    for (name, content, mode, time) in [
        ("random.bin", random.as_slice(), 0o600, 1_626_266_096),
        (
            "deep/text.txt",
            &b"the same line\n".repeat(20_000),
            0o600,
            1,
        ),
        ("nothing", b"", 0o600, 1_000_000_001),
        ("run.sh", b"#!/bin/sh\n", 0o700, 1_041_476_646),
        ("read only", b"kept", 0o400, 1_041_476_646),
        ("été à la plage.txt", b"sable", 0o600, 1_041_476_646),
        (long.as_str(), b"long", 0o600, 1_041_476_646),
    ] {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(folder.join(name))
            .unwrap();
        file.write_all(content).unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(time);
        file.set_times(FileTimes::new().set_modified(time)).unwrap();
    }
    symlink("deep/text.txt", folder.join("link")).unwrap();
    symlink("nowhere", folder.join("lost")).unwrap();
    for name in ["deep/er", "deep", "empty"] {
        let path = folder.join(name);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(1_286_705_410);
        File::open(path)
            .and_then(|folder| folder.set_times(FileTimes::new().set_modified(time)))
            .unwrap();
    }
    folder
}

#[test]
fn every_format_gives_back_what_went_in() {
    let root = scratch("round");
    let things = sample(&root);
    let before = look(&things);
    for format in WRITES {
        // The folder itself, as compressing it does.
        let packed = root.join(format!("packed.{format}"));
        pack(std::slice::from_ref(&things), false, &packed, &job()).unwrap();
        let out = root.join(format!("out {format}"));
        open(&packed, &out, &[]).unwrap();
        assert_eq!(look(&out.join("things")), before, "{format}");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 1, "{format}");
        // What it holds, as converting does.
        let inside = root.join(format!("inside.{format}"));
        pack(std::slice::from_ref(&things), true, &inside, &job()).unwrap();
        let out = root.join(format!("out inside {format}"));
        open(&inside, &out, &[]).unwrap();
        assert_eq!(look(&out), before, "{format}");
    }
    remove_tree(&root);
}

#[test]
fn a_file_is_what_it_begins_with() {
    let root = scratch("begins");
    fs::write(root.join("a.txt"), "hello").unwrap();
    for (made, called) in [
        ("a.zip", "zip.rar"),
        ("a.7z", "seven.zip"),
        ("a.tar.gz", "tarball.tar.xz"),
        ("a.tar", "plain.tgz"),
    ] {
        pack(&[root.join("a.txt")], false, &root.join(made), &job()).unwrap();
        fs::rename(root.join(made), root.join(called)).unwrap();
        let out = root.join(format!("{called} out"));
        open(&root.join(called), &out, &[]).unwrap();
        assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "hello");
    }
    remove_tree(&root);
}

/// bzip2, which only reads, and gzip in two parts with zeros after, as some
/// servers send it.
#[test]
fn other_tars_read_too() {
    let root = scratch("tars");
    fs::write(root.join("a.txt"), "hello ".repeat(5000)).unwrap();
    pack(&[root.join("a.txt")], false, &root.join("a.tar"), &job()).unwrap();
    let tar = fs::read(root.join("a.tar")).unwrap();
    let mut bzip2 = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::default());
    bzip2.write_all(&tar).unwrap();
    fs::write(root.join("a.tar.bz2"), bzip2.finish().unwrap()).unwrap();
    let mut parts = Vec::new();
    for half in tar.chunks(tar.len() / 2 + 1) {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gzip.write_all(half).unwrap();
        parts.extend(gzip.finish().unwrap());
    }
    parts.extend([0; 700]);
    fs::write(root.join("a.tar.gz"), parts).unwrap();
    for name in ["a.tar.bz2", "a.tar.gz"] {
        let out = root.join(format!("{name} out"));
        open(&root.join(name), &out, &[]).unwrap();
        assert_eq!(fs::read(out.join("a.txt")).unwrap().len(), 30_000, "{name}");
    }
    remove_tree(&root);
}

/// A tar with these entries: a name, its kind, and what's in it or where it
/// leads. Written by hand: the library refuses such names.
fn crafted(entries: &[(&str, tar::EntryType, &str)]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (name, kind, content) in entries {
        let mut header = tar::Header::new_ustar();
        header.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(*kind);
        header.set_mode(0o600);
        let data = if kind.is_file() {
            content.as_bytes()
        } else {
            header.as_old_mut().linkname[..content.len()].copy_from_slice(content.as_bytes());
            b""
        };
        header.set_size(data.len() as u64);
        header.set_cksum();
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(data);
        bytes.resize(bytes.len().next_multiple_of(512), 0);
    }
    bytes.resize(bytes.len() + 1024, 0);
    bytes
}

#[test]
fn nothing_lands_outside() {
    use tar::EntryType::{Directory, Link, Regular, Symlink};

    let root = scratch("outside");
    let elsewhere = root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let leads = elsewhere.display().to_string();
    fs::write(
        root.join("bad.tar"),
        crafted(&[
            ("../above.txt", Regular, "above"),
            ("/etc/absolute.txt", Regular, "absolute"),
            ("a/../../up.txt", Regular, "up"),
            // A link out, then a file through it, and one in its place.
            ("out", Symlink, &leads),
            ("out/through.txt", Regular, "through"),
            ("gone", Symlink, &leads),
            ("gone", Regular, "a file now"),
            // The same file as one outside.
            ("same", Link, "../elsewhere/secret"),
        ]),
    )
    .unwrap();
    fs::write(elsewhere.join("secret"), "secret").unwrap();
    let out = root.join("out");
    // It isn't in the archive, whatever is outside.
    assert_eq!(
        open(&root.join("bad.tar"), &out, &[]),
        Err(Failure::Said("bad.tar is damaged or incomplete".to_owned()))
    );
    assert!(!out.exists());

    fs::write(
        root.join("odd.tar"),
        crafted(&[
            ("./", Directory, ""),
            ("../above.txt", Regular, "above"),
            ("/etc/absolute.txt", Regular, "absolute"),
            ("a/../../up.txt", Regular, "up"),
            ("out", Symlink, &leads),
            ("out/through.txt", Regular, "through"),
            ("gone", Symlink, &leads),
            ("gone", Regular, "a file now"),
            ("away", Symlink, &leads),
            ("twice", Regular, "first"),
            ("same", Link, "twice"),
            ("twice", Regular, "second"),
            ("again", Link, "away"),
        ]),
    )
    .unwrap();
    open(&root.join("odd.tar"), &out, &[]).unwrap();
    let read = |name: &str| fs::read_to_string(out.join(name)).unwrap();
    assert_eq!(read("above.txt"), "above");
    assert_eq!(read("etc/absolute.txt"), "absolute");
    assert_eq!(read("a/up.txt"), "up");
    // The folder with a file in it stays; the link would hide it.
    assert_eq!(read("out/through.txt"), "through");
    assert_eq!(read("gone"), "a file now");
    // The last of two counts, and the copy of the first keeps what it had.
    assert_eq!(
        (read("twice"), read("same")),
        ("second".into(), "first".into())
    );
    // Links are made as they are, once nothing more is written.
    assert_eq!(fs::read_link(out.join("away")).unwrap(), elsewhere);
    assert_eq!(fs::read_link(out.join("again")).unwrap(), elsewhere);
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 1);
    assert!(!root.join("above.txt").exists() && !root.join("up.txt").exists());
    remove_tree(&root);
}

fn encrypted_zip(path: &Path, password: &str) {
    use zip::unstable::write::FileOptionsExt as _;

    let mut archive = zip::ZipWriter::new(File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let options = if path.ends_with("old.zip") {
        // Without the check AES has: only the file's checksum tells.
        options
            .with_deprecated_encryption(password.as_bytes())
            .unwrap()
    } else {
        options.with_aes_encryption(zip::AesMode::Aes256, password)
    };
    archive.start_file("docs/a.txt", options).unwrap();
    archive.write_all(b"hello\n").unwrap();
    archive.finish().unwrap();
}

fn encrypted_7z(path: &Path, password: &str) {
    use sevenz_rust2::encoder_options::AesEncoderOptions;
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderMethod};

    let mut archive = ArchiveWriter::new(File::create(path).unwrap()).unwrap();
    archive.set_encrypt_header(path.ends_with("names.7z"));
    archive.set_content_methods(vec![
        AesEncoderOptions::new(password.into()).into(),
        EncoderMethod::LZMA2.into(),
    ]);
    let entry = ArchiveEntry::new_file("docs/a.txt");
    archive
        .push_archive_entry(entry, Some(Cursor::new(b"hello\n")))
        .unwrap();
    archive.finish().unwrap();
}

/// `docs/a.txt`, "hello", from RAR itself: nothing else writes the format.
const RARS: [(&str, &str); 4] = [
    (
        "open.rar",
        "526172211a0701003392b5e50a010506000501018080005139e54f2002028600068600a48302f0d9ee6020303a368000010a646f63732f612e74787468656c6c6f0a95ace97f140202000300ed8301f0d9ee6080000104646f63731d77565103050400",
    ),
    (
        "locked.rar",
        "526172211a0701003392b5e50a010506000501018080003a4eae9252020331a000068600a48302f0d9ee60fc3dd07a8003010a646f63732f612e747874300100030f94f5c97aa6f5d6ffee923c80ba808e4dcce9f6fcde08144e855937fea06ddb212a43aab467e9dc661fe05f0792a5d7faf239964c9d041e26d44c0e9aff6ee815c440ddad07df7bc72f34ca331d77565103050400",
    ),
    (
        "names.rar",
        "526172211a0701002fe674b021040000010f5c39910356d911a8e20096046edae2e6b96cebebe38f3bbf3825066c9c80bc3b80b83902dc05bde370d28c223c3bb4b14722a4f97ec6f15d5e09160a5bfa13999167c3e3237931e30ea82851cd4819a8bbf4dedcab4611d81cc70baa18327eb4fc57180b83b05073ddb7eaf51540eb8649163ee7d35d5fbf12c483865e097f7583df3973ce27c7208dc0cea09ac9e89ff02262f364f38e20b3cb5baba64a5aecec485b8050e050ca7cc11e3d2be963b36fc806963423d00743e064f7cf76859fb3eaf58e13dfe9f1388876db5851b63ef0e233f8be4fe2e7ee64e0d4cc504c5e59715ee3abce55bed0a18368",
    ),
    (
        "rar4.rar",
        "526172211a0700cf907300000d00000000000000a7e7742484320010000000060000000320303a365c64ee521d330a00a4810000646f63735c612e74787432e7e18df13d7508d3e42798df7ad964e55bbe36a083c04fc43d7b00400700",
    ),
];

fn rar(root: &Path, name: &str) -> PathBuf {
    let (_, hex) = RARS.iter().find(|(known, _)| *known == name).unwrap();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    fs::write(root.join(name), bytes).unwrap();
    root.join(name)
}

#[test]
fn rar_reads() {
    let root = scratch("rar");
    let out = root.join("out");
    open(&rar(&root, "open.rar"), &out, &[]).unwrap();
    assert_eq!(
        fs::read_to_string(out.join("docs/a.txt")).unwrap(),
        "hello\n"
    );
    let about = fs::metadata(out.join("docs/a.txt")).unwrap();
    assert_eq!(about.mtime(), 1_626_266_096);
    remove_tree(&root);
}

#[test]
fn a_password_opens_every_format() {
    let root = scratch("password");
    let zips = ["new.zip", "old.zip"].map(|name| root.join(name));
    let sevens = ["content.7z", "names.7z"].map(|name| root.join(name));
    zips.iter().for_each(|path| encrypted_zip(path, "secret"));
    sevens.iter().for_each(|path| encrypted_7z(path, "secret"));
    let rars = ["locked.rar", "names.rar", "rar4.rar"].map(|name| rar(&root, name));
    for archive in zips.iter().chain(&sevens).chain(&rars) {
        let name = archive.display();
        let out = root.join("out");
        assert_eq!(open(archive, &out, &[]), Err(Failure::Locked), "{name}");
        assert_eq!(
            open(archive, &out, &["wrong", "Secret", ""]),
            Err(Failure::Locked),
            "{name}"
        );
        assert!(!out.exists(), "{name}");
        open(archive, &out, &["wrong", "secret"]).unwrap();
        let read = fs::read_to_string(out.join("docs/a.txt")).unwrap();
        assert_eq!(read, "hello\n", "{name}");
        remove_tree(&out);
    }
    // One without a password never minds the ones known.
    let out = root.join("out");
    open(&rar(&root, "open.rar"), &out, &["secret"]).unwrap();
    remove_tree(&root);
}

#[test]
fn a_damaged_archive_leaves_nothing() {
    let root = scratch("damaged");
    let things = sample(&root);
    let out = root.join("out");
    for format in WRITES {
        let archive = root.join(format!("cut.{format}"));
        pack(std::slice::from_ref(&things), false, &archive, &job()).unwrap();
        let bytes = fs::read(&archive).unwrap();
        fs::write(&archive, &bytes[..bytes.len() * 2 / 3]).unwrap();
        let said = format!("cut.{format} is damaged or incomplete");
        assert_eq!(open(&archive, &out, &[]), Err(Failure::Said(said)));
        assert!(!out.exists(), "{format}");
    }
    // Not an archive at all, and nothing at all.
    for (name, content) in [
        ("text.tar", "just some words".repeat(100)),
        ("no.zip", "".into()),
    ] {
        fs::write(root.join(name), content).unwrap();
        let said = format!("{name} is damaged or incomplete");
        assert_eq!(open(&root.join(name), &out, &[]), Err(Failure::Said(said)));
        assert!(!out.exists(), "{name}");
    }
    assert_eq!(
        open(&root.join("gone.zip"), &out, &[]),
        Err(Failure::Said(
            "Can't read gone.zip: no such file or directory".to_owned()
        ))
    );
    remove_tree(&root);
}

/// Two names for the same bytes, how a small ZIP fills a disk.
#[test]
fn a_zip_whose_files_overlap_is_refused() {
    let root = scratch("overlap");
    fs::write(root.join("a"), "the same").unwrap();
    fs::write(root.join("b"), "the same").unwrap();
    let archive = root.join("bomb.zip");
    pack(&[root.join("a"), root.join("b")], false, &archive, &job()).unwrap();
    let mut bytes = fs::read(&archive).unwrap();
    // Where the second one begins, in the list at the end.
    let listed: Vec<usize> = (0..bytes.len() - 4)
        .filter(|at| bytes[*at..].starts_with(b"PK\x01\x02"))
        .collect();
    bytes[listed[1] + 42..listed[1] + 46].fill(0);
    fs::write(&archive, bytes).unwrap();
    assert!(matches!(
        open(&archive, &root.join("out"), &[]),
        Err(Failure::Said(_))
    ));
    remove_tree(&root);
}

#[test]
fn what_is_there_already_stays() {
    let root = scratch("there");
    fs::write(root.join("a.txt"), "hello").unwrap();
    let archive = root.join("a.zip");
    pack(&[root.join("a.txt")], false, &archive, &job()).unwrap();
    fs::create_dir(root.join("a")).unwrap();
    fs::write(root.join("a/mine"), "mine").unwrap();
    assert!(open(&archive, &root.join("a"), &[]).is_err());
    assert_eq!(fs::read_to_string(root.join("a/mine")).unwrap(), "mine");
    // Nor does packing write over a file.
    let before = fs::read(&archive).unwrap();
    assert!(pack(&[root.join("a.txt")], false, &archive, &job()).is_err());
    assert_eq!(fs::read(&archive).unwrap(), before);
    remove_tree(&root);
}

#[test]
fn files_with_one_name_both_go_in() {
    let root = scratch("names");
    let inputs = [
        "x/notes.txt",
        "y/notes.txt",
        "z/notes.txt",
        "x/.hidden",
        "y/.hidden",
    ];
    for input in inputs {
        let path = root.join(input);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, input).unwrap();
    }
    let archive = root.join("all.tar");
    pack(
        &inputs.map(|input| root.join(input)),
        false,
        &archive,
        &job(),
    )
    .unwrap();
    let out = root.join("out");
    open(&archive, &out, &[]).unwrap();
    let names: Vec<String> = look(&out).into_keys().collect();
    assert_eq!(
        names,
        [
            ".hidden",
            ".hidden 2",
            "notes 2.txt",
            "notes 3.txt",
            "notes.txt"
        ]
    );
    assert_eq!(
        fs::read_to_string(out.join("notes 3.txt")).unwrap(),
        "z/notes.txt"
    );
    remove_tree(&root);
}

/// Told to stop, before it begins or once it's a bit in, nothing stays.
#[test]
fn stopping_leaves_nothing() {
    let root = scratch("stop");
    let things = [sample(&root)];
    let told = || Job::new(Arc::new(AtomicBool::new(true)), |_| {});
    // By the first thing it reports.
    let telling = || {
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stop);
        Job::new(stop, move |_| seen.store(true, Ordering::Relaxed))
    };
    let out = root.join("out");
    for format in WRITES {
        let archive = root.join(format!("a.{format}"));
        let packed = pack(&things, false, &archive, &told());
        assert_eq!(packed, Err(Failure::Stopped), "{format}");
        // These two report by the clock, and may be done before.
        if !matches!(format, "7z" | "tar.xz") {
            let packed = pack(&things, false, &archive, &telling());
            assert_eq!(packed, Err(Failure::Stopped), "{format}");
        }
        assert!(!archive.exists(), "{format}");
        pack(&things, false, &archive, &job()).unwrap();
        for job in [told(), telling()] {
            let extracted = extract(&archive, &out, &[], &job);
            assert_eq!(extracted, Err(Failure::Stopped), "{format}");
            assert!(!out.exists(), "{format}");
        }
    }
    remove_tree(&root);
}

#[test]
fn it_says_how_far_it_is() {
    let root = scratch("far");
    let things = sample(&root);
    let watch = || {
        let said = Arc::new(Mutex::new(Vec::new()));
        let hear = Arc::clone(&said);
        let job = Job::new(Arc::default(), move |far| hear.lock().unwrap().push(far));
        (job, said)
    };
    let archive = root.join("a.zip");
    let (job, packing) = watch();
    pack(std::slice::from_ref(&things), false, &archive, &job).unwrap();
    let (job, extracting) = watch();
    extract(&archive, &root.join("out"), &[], &job).unwrap();
    for said in [packing, extracting] {
        let said = said.lock().unwrap();
        assert!(said.is_sorted() && said.len() > 3, "{said:?}");
        assert!(said.iter().all(|far| (0.0..=1.0).contains(far)), "{said:?}");
        assert!(said.last().is_some_and(|last| *last > 0.9), "{said:?}");
    }
    remove_tree(&root);
}

#[test]
fn a_zip_keeps_the_time_here() {
    // Even seconds: ZIP counts by two.
    for seconds in [1_041_476_646, 1_626_266_096, 1_800_000_000] {
        let time = UNIX_EPOCH + Duration::from_secs(seconds);
        let kept = local::to_zip(time).unwrap();
        assert_eq!(local::from_zip(kept), Some(time));
    }
    // From before ZIP.
    assert_eq!(local::to_zip(UNIX_EPOCH), None);
}

#[test]
fn reading_goes_back_without_reading_twice() {
    let root = scratch("meter");
    let path = root.join("file");
    let bytes: Vec<u8> = (0..200_000_u32).map(|at| (at % 251) as u8).collect();
    fs::write(&path, &bytes).unwrap();
    let tally = Tally::new(&job(), bytes.len() as u64);
    let mut meter = Meter::open(&path, &tally).unwrap();
    let mut some = [0; 100];
    for at in [0, 30, 0, 5_000] {
        meter.seek(SeekFrom::Start(at)).unwrap();
        meter.read_exact(&mut some).unwrap();
        assert_eq!(some, bytes[at as usize..at as usize + 100]);
    }
    assert_eq!(tally.done.load(Ordering::Relaxed), Meter::BUFFER as u64);
    meter.seek(SeekFrom::End(-10)).unwrap();
    let mut rest = Vec::new();
    meter.read_to_end(&mut rest).unwrap();
    assert_eq!(rest, bytes[bytes.len() - 10..]);
    // Past the end there's nothing, and before the start is an error.
    meter.seek(SeekFrom::Start(300_000)).unwrap();
    assert_eq!(meter.read(&mut some).unwrap(), 0);
    assert!(meter.seek(SeekFrom::Current(-400_000)).is_err());
    remove_tree(&root);
}

#[test]
fn folders_made_read_only_go_too() {
    let root = scratch("read-only");
    let folder = root.join("a/b");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("c"), "").unwrap();
    for path in [&folder, &root.join("a")] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o500)).unwrap();
    }
    remove_tree(&root);
    assert!(!root.exists());
}
