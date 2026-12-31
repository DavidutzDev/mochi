use std::fs;
use std::io::Write as _;
use std::sync::Mutex;
use std::time::Duration;

use super::*;
use crate::files::{Dropped, Kind};

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("mochi-work-{name}-{}", std::process::id()));
    archive::remove(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn plan(steps: Vec<Step>) -> Plan {
    Plan {
        steps,
        done: "Done".into(),
        result: None,
    }
}

fn shell(script: &str, cwd: &Path) -> Step {
    Step::Run {
        program: "sh".into(),
        args: vec!["-c".into(), script.into()],
        cwd: cwd.to_owned(),
    }
}

/// An action as the panel starts it, on `files`, with no program installed.
fn work(action: &str, files: &[PathBuf]) -> Work {
    let files: Vec<Dropped> = files
        .iter()
        .map(|path| Dropped {
            path: path.clone(),
            kind: Kind::of(path),
        })
        .collect();
    let plan = actions::plan(action, &files, &|_: &str| false).unwrap();
    Work::new(action, plan)
}

async fn go(work: &mut Work) -> Ended {
    work.go(&Stop::default(), |_| {}).await
}

/// A ZIP of `a.txt`, with a password unless it's empty.
fn zip(path: &Path, password: &str) {
    let mut archive = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let options = if password.is_empty() {
        options
    } else {
        options.with_aes_encryption(zip::AesMode::Aes256, password)
    };
    archive.start_file("a.txt", options).unwrap();
    archive.write_all(b"hello").unwrap();
    archive.finish().unwrap();
}

/// What's in a folder, by name.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn plans_run_their_programs() {
    let dir = scratch("run");
    let steps = vec![
        Step::MakeDir(dir.join("made")),
        shell("echo hi > made/out.txt", &dir),
    ];
    assert_eq!(go(&mut Work::new("run", plan(steps))).await, Ended::Done);
    let out = fs::read_to_string(dir.join("made/out.txt")).unwrap();
    assert_eq!(out, "hi\n");
    let steps = vec![
        Step::MakeDir(dir.join("half")),
        shell("echo hi > half/way; echo broken >&2; exit 1", &dir),
    ];
    assert_eq!(
        go(&mut Work::new("run", plan(steps))).await,
        Ended::Failed("sh failed: broken".into())
    );
    // Its scratch folder went with it.
    assert_eq!(names(&dir), ["made"]);
    archive::remove(&dir);
}

#[tokio::test]
async fn stopping_kills_a_program_and_removes_what_it_made() {
    let dir = scratch("stop");
    zip(&dir.join("a.zip"), "");
    let steps = vec![
        Step::Extract {
            archive: dir.join("a.zip"),
            into: dir.join("a"),
        },
        shell("echo $$ > pid; exec sleep 30", &dir),
    ];
    let mut work = Work::new("run", plan(steps));
    let stop = Arc::new(Stop::default());
    let asks = Arc::clone(&stop);
    let running = tokio::spawn(async move { work.go(&stop, |_| {}).await });
    let pid = loop {
        let pid = fs::read_to_string(dir.join("pid")).unwrap_or_default();
        if pid.ends_with('\n') {
            break pid;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    assert!(dir.join("a/a.txt").exists());
    asks.ask();
    assert_eq!(running.await.unwrap(), Ended::Stopped);
    assert_eq!(names(&dir), ["a.zip", "pid"]);
    let process = PathBuf::from(format!("/proc/{}/exe", pid.trim()));
    for _ in 0..200 {
        if fs::read_link(&process).is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(fs::read_link(&process).is_err(), "sleep still runs");
    // Told before it began, it does nothing.
    let stop = Stop::default();
    stop.ask();
    let mut early = Work::new("run", plan(vec![shell("touch early", &dir)]));
    assert_eq!(early.go(&stop, |_| {}).await, Ended::Stopped);
    assert!(!dir.join("early").exists());
    archive::remove(&dir);
}

#[tokio::test]
async fn an_archive_waits_for_its_password() {
    let dir = scratch("password");
    let files: Vec<PathBuf> = [
        ("one", ""),
        ("two", "secret"),
        ("three", "secret"),
        ("four", "x"),
    ]
    .into_iter()
    .map(|(name, password)| {
        let path = dir.join(format!("{name}.zip"));
        zip(&path, password);
        path
    })
    .collect();
    let mut work = work("extract", &files);
    assert_eq!(go(&mut work).await, Ended::Locked);
    assert_eq!(work.archive(), Some(files[1].as_path()));
    assert!(!work.answered());
    // The one before it stays, and nothing of the one it's at.
    assert!(dir.join("one/a.txt").exists() && !dir.join("two").exists());
    assert_eq!(work.so_far().unwrap(), "Extracted 1 of the 4 archives");

    work.unlock("wrong");
    assert_eq!(go(&mut work).await, Ended::Locked);
    assert_eq!(work.archive(), Some(files[1].as_path()));
    assert!(work.answered());

    // The right one opens the next too, and the last asks for its own.
    work.unlock("secret");
    assert_eq!(go(&mut work).await, Ended::Locked);
    assert_eq!(work.archive(), Some(files[3].as_path()));
    assert!(!work.answered());
    assert!(dir.join("two/a.txt").exists() && dir.join("three/a.txt").exists());

    work.unlock("x");
    assert_eq!(go(&mut work).await, Ended::Done);
    assert_eq!(work.kept().len(), 4);
    // Nowhere in what a log prints.
    let printed = format!("{work:?}");
    assert!(!printed.contains("secret") && printed.contains("3 passwords"));
    work.undo().await;
    assert_eq!(names(&dir), ["four.zip", "one.zip", "three.zip", "two.zip"]);
    archive::remove(&dir);
}

#[tokio::test]
async fn a_conversion_waits_too_and_cleans_up() {
    let dir = scratch("convert");
    zip(&dir.join("locked.zip"), "secret");
    let mut work = work("to-tar.gz", &[dir.join("locked.zip")]);
    assert_eq!(go(&mut work).await, Ended::Locked);
    assert_eq!(work.so_far(), None);
    assert_eq!(names(&dir), ["locked.zip"]);
    work.unlock("secret");
    let far = Arc::new(Mutex::new(Vec::new()));
    let hear = Arc::clone(&far);
    let ended = work
        .go(&Stop::default(), move |at| hear.lock().unwrap().push(at))
        .await;
    assert_eq!(ended, Ended::Done);
    assert_eq!(names(&dir), ["locked.tar.gz", "locked.zip"]);
    let far = far.lock().unwrap();
    assert!(far.is_sorted() && far.last() <= Some(&1.0), "{far:?}");
    // The new one opens without a password.
    let back = Job::new(Arc::default(), |_| {});
    archive::extract(&dir.join("locked.tar.gz"), &dir.join("back"), &[], &back).unwrap();
    assert_eq!(names(&dir.join("back")), ["a.txt"]);
    archive::remove(&dir);
}
