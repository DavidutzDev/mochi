//! What can be done with dropped files, and how. Each action shows only
//! when it fits what was dropped and what it needs is there: images and
//! archives convert in Mochi itself, other files through a program, like
//! ffmpeg for videos and sound or LibreOffice for documents. New files go
//! next to the first dropped one, under a name that's free.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::files::{Dropped, Kind, free, unique};

/// An action to offer: a button, or a format under "Convert to".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    /// A conversion, shown with the formats.
    pub convert: bool,
}

/// The actions the settings name, in the order they're offered.
/// `convert` stands for every conversion.
pub const IDS: [&str; 6] = ["zip", "extract", "merge", "convert", "copy", "open"];

/// One thing to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Run a program in a folder.
    Run {
        program: String,
        args: Vec<OsString>,
        cwd: PathBuf,
    },
    /// Extract an archive into a folder it makes.
    Extract { archive: PathBuf, into: PathBuf },
    /// Pack files and folders into a new archive, of the format `output`'s
    /// extension says: them, or, `inside`, what the folders hold.
    Pack {
        inputs: Vec<PathBuf>,
        inside: bool,
        output: PathBuf,
    },
    /// Make a scratch folder, for a program to write in.
    MakeDir(PathBuf),
    /// Move a file, for a program that names its output itself.
    Move { from: PathBuf, to: PathBuf },
    /// Convert an image in Mochi itself, to the format `output`'s
    /// extension says.
    Image { input: PathBuf, output: PathBuf },
    /// Remove a scratch folder, once what's in it is packed.
    Remove(PathBuf),
}

impl Step {
    fn run(program: &str, args: Vec<OsString>, cwd: &Path) -> Self {
        Self::Run {
            program: program.to_owned(),
            args,
            cwd: cwd.to_owned(),
        }
    }

    /// The new file or folder it makes, which goes again when it's stopped.
    pub fn makes(&self) -> Option<PathBuf> {
        match self {
            Self::Extract { into, .. } => Some(into.clone()),
            Self::Pack { output, .. } | Self::Image { output, .. } => Some(output.clone()),
            Self::Move { to, .. } => Some(to.clone()),
            Self::Run { program, args, .. } if WRITES_LAST.contains(&program.as_str()) => {
                args.last().map(PathBuf::from)
            }
            Self::Run { .. } | Self::MakeDir(_) | Self::Remove(_) => None,
        }
    }

    /// Whether it counts in how far the plan is: the others take no time.
    pub fn counts(&self) -> bool {
        !matches!(self, Self::MakeDir(_) | Self::Move { .. } | Self::Remove(_))
    }
}

/// What an action does: its steps, then what to say and where the result
/// is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub done: String,
    pub result: Option<PathBuf>,
}

/// Programs whose last argument is the file they write.
const WRITES_LAST: [&str; 7] = [
    "ffmpeg", "pandoc", "magick", "convert", "vtracer", "pdfunite", "qpdf",
];

impl Plan {
    /// Its scratch folders, which never outlast it.
    pub fn scratch(&self) -> Vec<PathBuf> {
        self.steps
            .iter()
            .filter_map(|step| match step {
                Step::MakeDir(folder) | Step::Remove(folder) => Some(folder.clone()),
                _ => None,
            })
            .collect()
    }
}

/// A format files convert to.
struct Format {
    /// Its extension, which is also the action's id after `to-`.
    extension: &'static str,
    label: &'static str,
    /// What converts to it.
    from: &'static [Kind],
}

const FORMATS: [Format; 26] = [
    Format {
        extension: "png",
        label: "PNG",
        from: &[Kind::Image],
    },
    Format {
        extension: "jpg",
        label: "JPEG",
        from: &[Kind::Image],
    },
    Format {
        extension: "webp",
        label: "WebP",
        from: &[Kind::Image],
    },
    Format {
        extension: "gif",
        label: "GIF",
        from: &[Kind::Image, Kind::Video],
    },
    Format {
        extension: "bmp",
        label: "BMP",
        from: &[Kind::Image],
    },
    Format {
        extension: "tiff",
        label: "TIFF",
        from: &[Kind::Image],
    },
    Format {
        extension: "ico",
        label: "ICO",
        from: &[Kind::Image],
    },
    Format {
        extension: "svg",
        label: "SVG",
        from: &[Kind::Image],
    },
    Format {
        extension: "mp4",
        label: "MP4",
        from: &[Kind::Video],
    },
    Format {
        extension: "webm",
        label: "WebM",
        from: &[Kind::Video],
    },
    Format {
        extension: "mkv",
        label: "MKV",
        from: &[Kind::Video],
    },
    Format {
        extension: "mp3",
        label: "MP3",
        from: &[Kind::Video, Kind::Audio],
    },
    Format {
        extension: "ogg",
        label: "Ogg",
        from: &[Kind::Audio],
    },
    Format {
        extension: "flac",
        label: "FLAC",
        from: &[Kind::Audio],
    },
    Format {
        extension: "wav",
        label: "WAV",
        from: &[Kind::Audio],
    },
    Format {
        extension: "pdf",
        label: "PDF",
        from: &[Kind::Image, Kind::Document, Kind::Text],
    },
    Format {
        extension: "docx",
        label: "Word",
        from: &[Kind::Document, Kind::Text],
    },
    Format {
        extension: "odt",
        label: "ODT",
        from: &[Kind::Document, Kind::Text],
    },
    Format {
        extension: "html",
        label: "HTML",
        from: &[Kind::Document, Kind::Text],
    },
    Format {
        extension: "md",
        label: "Markdown",
        from: &[Kind::Document, Kind::Text],
    },
    Format {
        extension: "zip",
        label: "ZIP",
        from: &[Kind::Archive],
    },
    Format {
        extension: "7z",
        label: "7z",
        from: &[Kind::Archive],
    },
    Format {
        extension: "tar",
        label: "tar",
        from: &[Kind::Archive],
    },
    Format {
        extension: "tar.gz",
        label: "tar.gz",
        from: &[Kind::Archive],
    },
    Format {
        extension: "tar.xz",
        label: "tar.xz",
        from: &[Kind::Archive],
    },
    Format {
        extension: "tar.zst",
        label: "tar.zst",
        from: &[Kind::Archive],
    },
];

/// A video encoder ffmpeg may have: its name, what it reads as, and the
/// containers it goes in.
#[derive(Debug)]
pub struct Encoder {
    pub id: &'static str,
    pub label: &'static str,
    containers: &'static [&'static str],
}

/// The video encoders a conversion can pick, in the order offered: on the
/// CPU, then on NVIDIA's NVENC.
pub const ENCODERS: [Encoder; 10] = [
    Encoder {
        id: "libx264",
        label: "H.264",
        containers: &["mp4", "mkv"],
    },
    Encoder {
        id: "libx265",
        label: "HEVC",
        containers: &["mp4", "mkv"],
    },
    Encoder {
        id: "libsvtav1",
        label: "AV1",
        containers: &["mp4", "mkv", "webm"],
    },
    Encoder {
        id: "libaom-av1",
        label: "AV1 (libaom)",
        containers: &["mp4", "mkv", "webm"],
    },
    Encoder {
        id: "libvpx-vp9",
        label: "VP9",
        containers: &["webm", "mkv", "mp4"],
    },
    Encoder {
        id: "libvpx",
        label: "VP8",
        containers: &["webm", "mkv"],
    },
    Encoder {
        id: "h264_nvenc",
        label: "H.264 (NVIDIA)",
        containers: &["mp4", "mkv"],
    },
    Encoder {
        id: "hevc_nvenc",
        label: "HEVC (NVIDIA)",
        containers: &["mp4", "mkv"],
    },
    Encoder {
        id: "av1_nvenc",
        label: "AV1 (NVIDIA)",
        containers: &["mp4", "mkv", "webm"],
    },
    Encoder {
        id: "h264_amf",
        label: "H.264 (AMD)",
        containers: &["mp4", "mkv"],
    },
];

/// The encoders `ffmpeg -encoders` lists, among the ones offered.
pub fn encoders(listing: &str) -> Vec<&'static Encoder> {
    let listed: Vec<&str> = listing
        .lines()
        .filter(|line| line.trim_start().starts_with('V'))
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    ENCODERS
        .iter()
        .filter(|encoder| listed.contains(&encoder.id))
        .collect()
}

/// Makes the video conversions in `plan` use `encoder`, where it goes in
/// the file they write; the others keep ffmpeg's own pick.
pub fn use_encoder(plan: &mut Plan, encoder: &str) {
    let Some(encoder) = ENCODERS.iter().find(|known| known.id == encoder) else {
        return;
    };
    for step in &mut plan.steps {
        let Step::Run { program, args, .. } = step else {
            continue;
        };
        let Some(out) = args.last().map(PathBuf::from) else {
            continue;
        };
        if program == "ffmpeg" && encoder.containers.contains(&extension(&out).as_str()) {
            let at = args.len() - 1;
            args.splice(at..at, ["-c:v".into(), encoder.id.into()]);
        }
    }
}

/// Image formats Mochi reads and writes itself.
const NATIVE_READ: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];
const NATIVE_WRITE: [&str; 7] = ["png", "jpg", "webp", "gif", "bmp", "tiff", "ico"];

fn extension(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// A file's extension, whole for a compressed tar: `tar.gz`, not `gz`.
fn full_extension(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some((_, compression)) = name.split_once(".tar.") {
        return format!("tar.{compression}");
    }
    match extension(path).as_str() {
        "tgz" => "tar.gz".to_owned(),
        "txz" => "tar.xz".to_owned(),
        "tbz" | "tbz2" => "tar.bz2".to_owned(),
        "tzst" => "tar.zst".to_owned(),
        other => other.to_owned(),
    }
}

/// Which part of a RAR in parts a file is, from its name:
/// `film.part2.rar` is `film`, and the `2`.
fn part(path: &Path) -> Option<(String, String)> {
    let name = path.file_name()?.to_str()?;
    let stem = name.get(..name.len().checked_sub(4)?)?;
    let at = stem.rfind('.')?;
    let (whole, number) = (&stem[..at], stem[at + 1..].to_lowercase());
    let number = number.strip_prefix("part")?;
    let part = name.to_lowercase().ends_with(".rar")
        && !whole.is_empty()
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit());
    part.then(|| (whole.to_owned(), number.to_owned()))
}

/// The archives among `files`, each once: a RAR in parts reads from its
/// first, whichever of them were dropped.
fn archives(files: &[Dropped]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for file in files.iter().filter(|file| file.kind == Kind::Archive) {
        let first = match part(&file.path) {
            Some((whole, number)) if number.parse() != Ok(1) => {
                let first = format!("{:0>width$}", 1, width = number.len());
                // `part` as it's written there: Part2.rar goes with Part1.rar.
                let name = name(&file.path);
                let at = whole.len() + ".part".len();
                file.path.with_file_name(format!(
                    "{}{first}{}",
                    &name[..at],
                    &name[at + number.len()..]
                ))
            }
            _ => file.path.clone(),
        };
        if !found.contains(&first) {
            found.push(first);
        }
    }
    found
}

/// A file's name without its extension: all of it for a compressed tar, and
/// without the number for a part of a RAR.
fn full_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.to_lowercase().find(".tar.") {
        Some(at) => name[..at].to_owned(),
        None => part(path).map_or_else(|| stem(path), |(whole, _)| whole),
    }
}

/// The same format under another spelling, like jpeg and jpg.
fn same_format(extension: &str, target: &str) -> bool {
    let normal = |extension: &str| {
        match extension {
            "jpeg" => "jpg",
            "tif" => "tiff",
            "htm" => "html",
            "markdown" => "md",
            other => other,
        }
        .to_owned()
    };
    normal(extension) == normal(target)
}

/// The first program of `programs` that's installed.
fn pick<'a>(programs: &[&'a str], installed: &impl Fn(&str) -> bool) -> Option<&'a str> {
    programs.iter().copied().find(|program| installed(program))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn os(path: &Path) -> OsString {
    path.as_os_str().to_owned()
}

/// The actions that fit `files`, among `enabled`, with what's installed.
pub fn offered(
    files: &[Dropped],
    enabled: &[String],
    installed: &impl Fn(&str) -> bool,
) -> Vec<Action> {
    let wants = |id: &str| enabled.iter().any(|enabled| enabled == id);
    let button = |id: &str, label: &str, icon| Action {
        id: id.to_owned(),
        label: label.to_owned(),
        icon,
        convert: false,
    };
    let mut actions = Vec::new();
    for (id, label, icon) in [
        ("zip", "Compress", "folder_zip"),
        ("extract", "Extract", "unarchive"),
        ("merge", "Merge PDFs", "picture_as_pdf"),
    ] {
        if wants(id) && plan(id, files, installed).is_ok() {
            actions.push(button(id, label, icon));
        }
    }
    if wants("convert") {
        for format in &FORMATS {
            let id = format!("to-{}", format.extension);
            if plan(&id, files, installed).is_ok() {
                actions.push(Action {
                    id,
                    label: format.label.to_owned(),
                    icon: "transform",
                    convert: true,
                });
            }
        }
    }
    for (id, label, icon) in [
        ("copy", "Copy paths", "content_copy"),
        ("open", "Open", "open_in_new"),
    ] {
        if wants(id) && plan(id, files, installed).is_ok() {
            actions.push(button(id, label, icon));
        }
    }
    actions
}

/// The icon for an action on `files`, for its progress bubble: what the
/// files are, or what it makes.
pub fn icon(action: &str, files: &[Dropped]) -> &'static str {
    match action {
        "zip" => return "folder_zip",
        "extract" => return "unarchive",
        "merge" => return "picture_as_pdf",
        _ => {}
    }
    match files.first().map(|file| file.kind) {
        Some(Kind::Image) => "image",
        Some(Kind::Video) => "movie",
        Some(Kind::Audio) => "music_note",
        Some(Kind::Pdf | Kind::Document | Kind::Text) => "description",
        Some(Kind::Archive) => "folder_zip",
        _ => "draft",
    }
}

/// What to install for what was dropped, when the program that would
/// handle it is missing: "Install ffmpeg to convert videos".
pub fn missing(
    files: &[Dropped],
    enabled: &[String],
    installed: &impl Fn(&str) -> bool,
) -> Vec<String> {
    let wants = |id: &str| enabled.iter().any(|enabled| enabled == id);
    let has = |kind: Kind| files.iter().any(|file| file.kind == kind);
    let any = |programs: &[&str]| programs.iter().any(|program| installed(program));
    let mut hints = Vec::new();
    let mut hint = |needed: bool, text: &str| {
        if needed {
            hints.push(text.to_owned());
        }
    };
    if wants("convert") {
        let tool = |kind: Kind, programs: &[&str]| has(kind) && !any(programs);
        hint(
            tool(Kind::Video, &["ffmpeg"]),
            "Install ffmpeg to convert videos",
        );
        hint(
            tool(Kind::Audio, &["ffmpeg"]),
            "Install ffmpeg to convert sound",
        );
        hint(
            tool(Kind::Image, &["vtracer"]),
            "Install vtracer to convert images to SVG",
        );
        let unreadable = files.iter().any(|file| {
            file.kind == Kind::Image && !NATIVE_READ.contains(&extension(&file.path).as_str())
        });
        hint(
            unreadable && !any(&["magick", "convert"]),
            "Install ImageMagick to convert HEIC, AVIF and SVG images",
        );
        hint(
            tool(Kind::Document, &["soffice", "libreoffice"]),
            "Install LibreOffice to convert documents",
        );
        hint(
            tool(Kind::Text, &["pandoc"]),
            "Install pandoc to convert Markdown and HTML",
        );
    }
    let pdfs = files.iter().filter(|file| file.kind == Kind::Pdf).count();
    hint(
        wants("merge") && pdfs >= 2 && !any(&["pdfunite", "qpdf"]),
        "Install poppler or qpdf to merge PDFs",
    );
    hints
}

/// How to do `action` to `files`, or why it can't be.
pub fn plan(
    action: &str,
    files: &[Dropped],
    installed: &impl Fn(&str) -> bool,
) -> Result<Plan, String> {
    let first = files.first().ok_or("nothing was dropped")?;
    let parent = first
        .path
        .parent()
        .unwrap_or_else(|| Path::new("/"))
        .to_path_buf();
    let missing = |what: &str| format!("{what} needs a program that isn't installed");
    if let Some(target) = action.strip_prefix("to-") {
        return convert(target, files, installed);
    }
    match action {
        "zip" => {
            let stem = match files {
                // A folder's name has no extension: `mochi-0.5` is all of it.
                [one] if one.kind == Kind::Folder => name(&one.path),
                [one] => stem(&one.path),
                _ => "Archive".to_owned(),
            };
            let out = unique(&parent, &stem, "zip");
            Ok(Plan {
                steps: vec![Step::Pack {
                    inputs: files.iter().map(|file| file.path.clone()).collect(),
                    inside: false,
                    output: out.clone(),
                }],
                done: format!("Saved {}", name(&out)),
                result: Some(out),
            })
        }
        "extract" => {
            let archives = archives(files);
            let mut folders: Vec<PathBuf> = Vec::new();
            for archive in &archives {
                let directory = archive.parent().unwrap_or(&parent);
                folders.push(free(directory, &full_stem(archive), "", &folders));
            }
            let last = folders.last().ok_or("no archive was dropped")?.clone();
            Ok(Plan {
                done: match folders.len() {
                    1 => format!("Extracted to {}", name(&last)),
                    count => format!("Extracted {count} archives"),
                },
                steps: archives
                    .into_iter()
                    .zip(folders)
                    .map(|(archive, into)| Step::Extract { archive, into })
                    .collect(),
                result: Some(last),
            })
        }
        "merge" => {
            let pdfs: Vec<&Dropped> = files.iter().filter(|file| file.kind == Kind::Pdf).collect();
            if pdfs.len() < 2 {
                return Err("merging takes two PDFs or more".into());
            }
            let out = unique(&parent, "Merged", "pdf");
            let inputs = pdfs.iter().map(|pdf| os(&pdf.path));
            let program =
                pick(&["pdfunite", "qpdf"], installed).ok_or_else(|| missing("Merging"))?;
            let args: Vec<OsString> = if program == "pdfunite" {
                inputs.chain([os(&out)]).collect()
            } else {
                [OsString::from("--empty"), "--pages".into()]
                    .into_iter()
                    .chain(inputs)
                    .chain(["--".into(), os(&out)])
                    .collect()
            };
            Ok(Plan {
                steps: vec![Step::run(program, args, &parent)],
                done: format!("Saved {}", name(&out)),
                result: Some(out),
            })
        }
        "copy" => {
            if !installed("wl-copy") {
                return Err(missing("Copying"));
            }
            let text: Vec<String> = files
                .iter()
                .map(|file| file.path.display().to_string())
                .collect();
            Ok(Plan {
                steps: vec![Step::run(
                    "wl-copy",
                    vec!["--".into(), text.join("\n").into()],
                    &parent,
                )],
                done: if files.len() == 1 {
                    "Copied the path".into()
                } else {
                    format!("Copied {} paths", files.len())
                },
                result: None,
            })
        }
        "open" => {
            if !installed("xdg-open") {
                return Err(missing("Opening"));
            }
            Ok(Plan {
                steps: files
                    .iter()
                    .take(10)
                    .map(|file| Step::run("xdg-open", vec![os(&file.path)], &parent))
                    .collect(),
                done: "Opened".into(),
                result: None,
            })
        }
        other => Err(format!("no action {other}")),
    }
}

/// Converts every dropped file that can become `target` and isn't one
/// already.
fn convert(
    target: &str,
    files: &[Dropped],
    installed: &impl Fn(&str) -> bool,
) -> Result<Plan, String> {
    let format = FORMATS
        .iter()
        .find(|format| format.extension == target)
        .ok_or_else(|| format!("no format {target}"))?;
    // Of an archive in parts, only the first.
    let others = files.iter().filter(|file| file.kind != Kind::Archive);
    let archives = archives(files).into_iter().map(|path| Dropped {
        path,
        kind: Kind::Archive,
    });
    let inputs: Vec<Dropped> = others
        .cloned()
        .chain(archives)
        .filter(|file| {
            format.from.contains(&file.kind) && !same_format(&full_extension(&file.path), target)
        })
        .collect();
    if inputs.is_empty() {
        return Err(format!("nothing dropped converts to {}", format.label));
    }
    // The files whose program is missing stay as they are; the others
    // convert. Only when none can is it an error.
    let mut steps = Vec::new();
    // `cat.webp` and `cat.gif` both want `cat.png`: the second gets another.
    let mut made: Vec<PathBuf> = Vec::new();
    let mut first_error = None;
    for file in &inputs {
        let directory = file
            .path
            .parent()
            .unwrap_or_else(|| Path::new("/"))
            .to_path_buf();
        let out = free(&directory, &full_stem(&file.path), target, &made);
        match convert_one(file, &out, target, installed) {
            Ok(more) => {
                steps.extend(more);
                made.push(out);
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    let Some(last) = made.last().cloned() else {
        return Err(first_error.unwrap_or_else(|| format!("nothing converts to {}", format.label)));
    };
    Ok(Plan {
        done: match made.len() {
            1 => format!("Saved {}", name(&last)),
            count => format!("Converted {count} files to {}", format.label),
        },
        steps,
        result: Some(last),
    })
}

/// The steps that make `out` from `file`.
fn convert_one(
    file: &Dropped,
    out: &Path,
    target: &str,
    installed: &impl Fn(&str) -> bool,
) -> Result<Vec<Step>, String> {
    let source = extension(&file.path);
    let directory = out.parent().unwrap_or_else(|| Path::new("/")).to_path_buf();
    let needs = |what: &str| format!("converting to {target} needs {what}");
    let input = os(&file.path);
    let ffmpeg = |extra: &[&str]| -> Result<Vec<Step>, String> {
        if !installed("ffmpeg") {
            return Err(needs("ffmpeg"));
        }
        let args = ["-nostdin", "-loglevel", "error", "-i"]
            .into_iter()
            .map(OsString::from)
            .chain([input.clone()])
            .chain(extra.iter().map(OsString::from))
            .chain([os(out)])
            .collect();
        Ok(vec![Step::run("ffmpeg", args, &directory)])
    };
    match (file.kind, target) {
        (Kind::Image, "svg") => {
            if !installed("vtracer") {
                return Err(needs("vtracer"));
            }
            Ok(vec![Step::run(
                "vtracer",
                vec!["--input".into(), input, "--output".into(), os(out)],
                &directory,
            )])
        }
        (Kind::Image, _)
            if NATIVE_READ.contains(&source.as_str()) && NATIVE_WRITE.contains(&target) =>
        {
            Ok(vec![Step::Image {
                input: file.path.clone(),
                output: out.to_owned(),
            }])
        }
        (Kind::Image, _) => {
            let program =
                pick(&["magick", "convert"], installed).ok_or_else(|| needs("ImageMagick"))?;
            Ok(vec![Step::run(program, vec![input, os(out)], &directory)])
        }
        (Kind::Video, "gif") => ffmpeg(&["-vf", "fps=12,scale=480:-1:flags=lanczos"]),
        (Kind::Video, "mp3") => ffmpeg(&["-vn"]),
        (Kind::Video | Kind::Audio, _) => ffmpeg(&[]),
        // Office files convert through LibreOffice, Markdown and HTML
        // through pandoc; a PDF from those goes through LibreOffice too.
        (Kind::Document, "pdf" | "docx" | "odt" | "html") | (Kind::Text, "pdf") => {
            let program =
                pick(&["soffice", "libreoffice"], installed).ok_or_else(|| needs("LibreOffice"))?;
            // It names the file itself, in the folder it's given: a
            // folder of its own, then the free name.
            let temporary = directory.join(format!(".mochi-convert-{}", std::process::id()));
            Ok(vec![
                Step::MakeDir(temporary.clone()),
                Step::run(
                    program,
                    vec![
                        "--headless".into(),
                        "--convert-to".into(),
                        target.into(),
                        "--outdir".into(),
                        os(&temporary),
                        input,
                    ],
                    &directory,
                ),
                Step::Move {
                    from: temporary.join(format!("{}.{target}", stem(&file.path))),
                    to: out.to_owned(),
                },
            ])
        }
        (Kind::Document | Kind::Text, _) => {
            if !installed("pandoc") {
                return Err(needs("pandoc"));
            }
            Ok(vec![Step::run(
                "pandoc",
                vec![input, "-o".into(), os(out)],
                &directory,
            )])
        }
        (Kind::Archive, _) => Ok(repack(&file.path, out, &directory)),
        _ => Err(format!("{} doesn't convert to {target}", name(&file.path))),
    }
}

/// An archive in another format: its files out into a scratch folder,
/// then packed again, what was in the old one and not the folder.
fn repack(archive: &Path, out: &Path, directory: &Path) -> Vec<Step> {
    // `out`'s name is free, and so is this one with it.
    let scratch = directory.join(format!(
        ".mochi-repack-{}-{}",
        std::process::id(),
        name(out)
    ));
    vec![
        Step::Extract {
            archive: archive.to_owned(),
            into: scratch.clone(),
        },
        Step::Pack {
            inputs: vec![scratch.clone()],
            inside: true,
            output: out.to_owned(),
        },
        Step::Remove(scratch),
    ]
}

pub fn name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Converts an image in Mochi itself: decodes it, then writes the format
/// `output`'s extension names. JPEG has no transparency, so it goes on
/// white; an icon is at most 256 pixels a side.
pub fn convert_image(input: &Path, output: &Path) -> Result<(), String> {
    let image = image::ImageReader::open(input)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| format!("can't read {}: {error}", name(input)))?
        .decode()
        .map_err(|error| format!("can't read {}: {error}", name(input)))?;
    let image = match extension(output).as_str() {
        "jpg" | "jpeg" => {
            let mut flat = image::RgbImage::new(image.width(), image.height());
            for (x, y, pixel) in image.to_rgba8().enumerate_pixels() {
                let alpha = f32::from(pixel[3]) / 255.0;
                let blend = |channel: u8| {
                    (f32::from(channel) * alpha + 255.0 * (1.0 - alpha)).round() as u8
                };
                flat.put_pixel(
                    x,
                    y,
                    image::Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]),
                );
            }
            image::DynamicImage::ImageRgb8(flat)
        }
        "ico" if image.width() > 256 || image.height() > 256 => image.thumbnail(256, 256),
        _ => image,
    };
    image
        .save(output)
        .map_err(|error| format!("can't write {}: {error}", name(output)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, kind: Kind) -> Dropped {
        Dropped {
            path: PathBuf::from(path),
            kind,
        }
    }

    fn ids(actions: &[Action]) -> Vec<String> {
        actions.iter().map(|action| action.id.clone()).collect()
    }

    fn all() -> Vec<String> {
        IDS.iter().map(|id| (*id).to_owned()).collect()
    }

    fn args(step: &Step) -> Vec<String> {
        match step {
            Step::Run { args, .. } => args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
            other => panic!("not a program: {other:?}"),
        }
    }

    #[test]
    fn images_convert_without_any_program() {
        let nothing = |_: &str| false;
        let webp = [file("/nowhere/cat.webp", Kind::Image)];
        let found = ids(&offered(&webp, &all(), &nothing));
        assert_eq!(
            found,
            [
                "zip", "to-png", "to-jpg", "to-gif", "to-bmp", "to-tiff", "to-ico"
            ]
        );
        let converted = plan("to-png", &webp, &nothing).unwrap();
        assert_eq!(
            converted.steps,
            [Step::Image {
                input: "/nowhere/cat.webp".into(),
                output: "/nowhere/cat.png".into()
            }]
        );
        // With the programs, SVG and PDF too.
        let everything = |_: &str| true;
        let found = ids(&offered(&webp, &all(), &everything));
        assert!(found.contains(&"to-svg".to_owned()) && found.contains(&"to-pdf".to_owned()));
        // HEIC needs ImageMagick to read.
        let heic = [file("/nowhere/photo.heic", Kind::Image)];
        assert!(plan("to-jpg", &heic, &nothing).is_err());
        let convert = plan("to-jpg", &heic, &|program: &str| program == "magick").unwrap();
        assert_eq!(
            args(&convert.steps[0]),
            ["/nowhere/photo.heic", "/nowhere/photo.jpg"]
        );
    }

    #[test]
    fn other_files_convert_through_their_programs() {
        let everything = |_: &str| true;
        let video = [file("/nowhere/clip.mkv", Kind::Video)];
        let found = ids(&offered(&video, &all(), &everything));
        assert!(found.contains(&"to-gif".to_owned()) && found.contains(&"to-mp3".to_owned()));
        assert!(!found.contains(&"to-mkv".to_owned()));
        let mp3 = plan("to-mp3", &video, &everything).unwrap();
        assert_eq!(
            args(&mp3.steps[0]),
            [
                "-nostdin",
                "-loglevel",
                "error",
                "-i",
                "/nowhere/clip.mkv",
                "-vn",
                "/nowhere/clip.mp3"
            ]
        );

        let doc = [file("/nowhere/report.docx", Kind::Document)];
        let pdf = plan("to-pdf", &doc, &|program: &str| program == "soffice").unwrap();
        assert!(matches!(pdf.steps[0], Step::MakeDir(_)));
        assert!(
            matches!(&pdf.steps[2], Step::Move { to, .. } if to == Path::new("/nowhere/report.pdf"))
        );
        let md = plan("to-md", &doc, &|program: &str| program == "pandoc").unwrap();
        assert_eq!(
            args(&md.steps[0]),
            ["/nowhere/report.docx", "-o", "/nowhere/report.md"]
        );
        // Nothing converts a folder.
        let folder = [file("/nowhere/stuff", Kind::Folder)];
        assert!(
            offered(&folder, &all(), &everything)
                .iter()
                .all(|action| !action.convert)
        );
    }

    #[test]
    fn archives_convert_to_other_archives() {
        // In Mochi itself, so with nothing installed.
        let nothing = |_: &str| false;
        let seven = [file("/nowhere/backup.7z", Kind::Archive)];
        assert_eq!(
            ids(&offered(&seven, &all(), &nothing)),
            [
                "zip",
                "extract",
                "to-zip",
                "to-tar",
                "to-tar.gz",
                "to-tar.xz",
                "to-tar.zst"
            ]
        );
        assert!(missing(&seven, &all(), &nothing).is_empty());
        // A compressed tar is that format, not "gz".
        for name in ["backup.tar.gz", "backup.tgz"] {
            let tarball = [file(&format!("/nowhere/{name}"), Kind::Archive)];
            let found = ids(&offered(&tarball, &all(), &nothing));
            assert!(!found.contains(&"to-tar.gz".to_owned()), "{name}");
            assert!(found.contains(&"to-7z".to_owned()), "{name}");
        }
        let tarball = [file("/nowhere/backup.tar.gz", Kind::Archive)];
        let zip = plan("to-zip", &tarball, &nothing).unwrap();
        let Step::Extract { archive, into } = &zip.steps[0] else {
            panic!("{:?}", zip.steps)
        };
        assert_eq!(archive, Path::new("/nowhere/backup.tar.gz"));
        assert_eq!(
            zip.steps[1..],
            [
                Step::Pack {
                    inputs: vec![into.clone()],
                    inside: true,
                    output: "/nowhere/backup.zip".into(),
                },
                Step::Remove(into.clone()),
            ]
        );
        assert_eq!(zip.scratch(), std::slice::from_ref(into));
        assert_eq!(zip.done, "Saved backup.zip");
    }

    #[test]
    fn a_rar_in_parts_is_one_archive() {
        let nothing = |_: &str| false;
        let archive = |name: &str| file(&format!("/nowhere/{name}"), Kind::Archive);
        // Whichever were dropped, in any order, it begins with the first.
        for dropped in [
            vec!["film.part01.rar", "film.part02.rar", "film.part03.rar"],
            vec!["film.part03.rar", "film.part01.rar"],
            vec!["film.part02.rar"],
        ] {
            let files: Vec<Dropped> = dropped.into_iter().map(archive).collect();
            let extract = plan("extract", &files, &nothing).unwrap();
            assert_eq!(
                extract.steps,
                [Step::Extract {
                    archive: "/nowhere/film.part01.rar".into(),
                    into: "/nowhere/film".into()
                }]
            );
            assert_eq!(extract.done, "Extracted to film");
            let zip = plan("to-zip", &files, &nothing).unwrap();
            assert_eq!(zip.done, "Saved film.zip");
        }
        assert_eq!(
            archives(&[archive("A.Part2.RAR")]),
            [PathBuf::from("/nowhere/A.Part1.RAR")]
        );
        // Names that only look like it.
        for name in [
            "my.party.rar",
            "part2.rar",
            "film.part2.zip",
            "é.rar",
            "rar",
        ] {
            assert_eq!(part(Path::new(name)), None, "{name}");
        }
    }

    #[test]
    fn two_results_never_get_one_name() {
        let nothing = |_: &str| false;
        let archives = [
            file("/nowhere/backup.zip", Kind::Archive),
            file("/nowhere/backup.tar.gz", Kind::Archive),
        ];
        let into =
            |plan: Plan| -> Vec<PathBuf> { plan.steps.iter().filter_map(Step::makes).collect() };
        assert_eq!(
            into(plan("extract", &archives, &nothing).unwrap()),
            [
                PathBuf::from("/nowhere/backup"),
                PathBuf::from("/nowhere/backup 2")
            ]
        );
        let images = [
            file("/nowhere/cat.webp", Kind::Image),
            file("/nowhere/cat.gif", Kind::Image),
        ];
        assert_eq!(
            into(plan("to-png", &images, &nothing).unwrap()),
            [
                PathBuf::from("/nowhere/cat.png"),
                PathBuf::from("/nowhere/cat 2.png")
            ]
        );
    }

    #[test]
    fn conversions_take_the_encoder_picked() {
        let listing = " V....D libx264  H.264\n V....D h264_nvenc  NVENC\n A....D aac  AAC\n V..... libvpx-vp9  VP9\n";
        let ids: Vec<&str> = encoders(listing).iter().map(|encoder| encoder.id).collect();
        assert_eq!(ids, ["libx264", "libvpx-vp9", "h264_nvenc"]);

        let everything = |_: &str| true;
        let video = [file("/nowhere/clip.mkv", Kind::Video)];
        let mut mp4 = plan("to-mp4", &video, &everything).unwrap();
        use_encoder(&mut mp4, "h264_nvenc");
        let words = args(&mp4.steps[0]);
        assert_eq!(
            &words[words.len() - 3..],
            ["-c:v", "h264_nvenc", "/nowhere/clip.mp4"]
        );
        // H.264 doesn't go in WebM: ffmpeg picks.
        let mut webm = plan("to-webm", &video, &everything).unwrap();
        use_encoder(&mut webm, "h264_nvenc");
        assert!(!args(&webm.steps[0]).contains(&"-c:v".to_owned()));
    }

    #[test]
    fn plans_know_what_they_make() {
        let everything = |_: &str| true;
        let videos = [
            file("/nowhere/a.mp4", Kind::Video),
            file("/nowhere/b.mkv", Kind::Video),
        ];
        let made =
            |plan: Plan| -> Vec<PathBuf> { plan.steps.iter().filter_map(Step::makes).collect() };
        assert_eq!(
            made(plan("to-webm", &videos, &everything).unwrap()),
            [
                PathBuf::from("/nowhere/a.webm"),
                PathBuf::from("/nowhere/b.webm")
            ]
        );
        let archive = [file("/nowhere/backup.zip", Kind::Archive)];
        assert_eq!(
            made(plan("extract", &archive, &everything).unwrap()),
            [PathBuf::from("/nowhere/backup")]
        );
        // Copying makes nothing to undo.
        assert!(made(plan("copy", &videos, &everything).unwrap()).is_empty());
    }

    #[test]
    fn missing_programs_are_named() {
        let nothing = |_: &str| false;
        let files = [
            file("/nowhere/clip.mp4", Kind::Video),
            file("/nowhere/cat.webp", Kind::Image),
        ];
        assert_eq!(
            missing(&files, &all(), &nothing),
            [
                "Install ffmpeg to convert videos",
                "Install vtracer to convert images to SVG"
            ]
        );
        // The image still converts to GIF without ffmpeg for the video.
        let gif = plan("to-gif", &files, &nothing).unwrap();
        assert_eq!(gif.steps.len(), 1);
        let everything = |_: &str| true;
        assert!(missing(&files, &all(), &everything).is_empty());
        // Conversions turned off say nothing.
        assert!(missing(&files, &["zip".to_owned()], &nothing).is_empty());
    }

    #[test]
    fn actions_fit_what_was_dropped() {
        let everything = |_: &str| true;
        let pdfs = [
            file("/nowhere/a.pdf", Kind::Pdf),
            file("/nowhere/b.pdf", Kind::Pdf),
        ];
        assert_eq!(
            ids(&offered(&pdfs, &all(), &everything)),
            ["zip", "merge", "copy", "open"]
        );
        let archive = [file("/nowhere/backup.tar.gz", Kind::Archive)];
        assert!(ids(&offered(&archive, &all(), &everything)).contains(&"extract".to_owned()));
        // The settings pick.
        assert_eq!(
            ids(&offered(&pdfs, &["merge".to_owned()], &everything)),
            ["merge"]
        );
    }

    #[test]
    fn plans_name_their_programs_and_results() {
        let only = |name: &'static str| move |program: &str| program == name;
        let pdfs = [
            file("/nowhere/a.pdf", Kind::Pdf),
            file("/nowhere/b.pdf", Kind::Pdf),
        ];
        let merge = plan("merge", &pdfs, &only("pdfunite")).unwrap();
        assert_eq!(
            args(&merge.steps[0]),
            ["/nowhere/a.pdf", "/nowhere/b.pdf", "/nowhere/Merged.pdf"]
        );
        let zip = plan("zip", &pdfs, &only("")).unwrap();
        assert_eq!(
            zip.steps,
            [Step::Pack {
                inputs: vec!["/nowhere/a.pdf".into(), "/nowhere/b.pdf".into()],
                inside: false,
                output: "/nowhere/Archive.zip".into()
            }]
        );
        assert_eq!(zip.done, "Saved Archive.zip");
        // A folder's name has no extension to leave out.
        let folder = [file("/nowhere/mochi-0.5", Kind::Folder)];
        let zip = plan("zip", &folder, &only("")).unwrap();
        assert_eq!(zip.done, "Saved mochi-0.5.zip");

        let archive = [file("/nowhere/backup.tar.gz", Kind::Archive)];
        let extract = plan("extract", &archive, &only("")).unwrap();
        assert_eq!(
            extract.steps,
            [Step::Extract {
                archive: "/nowhere/backup.tar.gz".into(),
                into: "/nowhere/backup".into()
            }]
        );
        assert_eq!(extract.done, "Extracted to backup");
    }

    #[test]
    fn images_really_convert() {
        let dir = std::env::temp_dir().join(format!("mochi-drop-image-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut source = image::RgbaImage::new(300, 200);
        source.put_pixel(0, 0, image::Rgba([255, 0, 0, 0]));
        let webp = dir.join("cat.webp");
        image::DynamicImage::ImageRgba8(source).save(&webp).unwrap();
        for target in NATIVE_WRITE {
            let out = dir.join(format!("cat.{target}"));
            convert_image(&webp, &out).unwrap();
            let back = image::open(&out).unwrap();
            assert!(back.width() > 0, "{target}");
        }
        // A transparent pixel lands on white in a JPEG; an icon shrinks.
        let jpeg = image::open(dir.join("cat.jpg")).unwrap().to_rgb8();
        assert!(jpeg.get_pixel(0, 0)[1] > 200);
        assert!(image::open(dir.join("cat.ico")).unwrap().width() <= 256);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
