//! Lists the QML view files of the source tree for `mochi-ui --coverage`: the
//! stems of every `modules/<id>/qml/*.qml` and `examples/demo/qml/*.qml`, by
//! module. Goes away with the QML (unit F4).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn stems(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut stems: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "qml"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    stems.sort();
    stems
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let root = manifest.join("../..");
    let mut modules: Vec<(String, PathBuf)> = Vec::new();
    let modules_dir = root.join("modules");
    println!("cargo::rerun-if-changed={}", modules_dir.display());
    if let Ok(entries) = fs::read_dir(&modules_dir) {
        for entry in entries.filter_map(Result::ok) {
            let qml = entry.path().join("qml");
            if qml.is_dir() {
                modules.push((entry.file_name().to_string_lossy().into_owned(), qml));
            }
        }
    }
    modules.push(("demo".into(), root.join("examples/demo/qml")));
    modules.sort();

    let mut out = String::from(
        "/// QML view stems by module, read from the source tree at build time.\n\
         pub(crate) const QML: &[(&str, &[&str])] = &[\n",
    );
    for (module, dir) in &modules {
        println!("cargo::rerun-if-changed={}", dir.display());
        let list: Vec<String> = stems(dir).iter().map(|stem| format!("{stem:?}")).collect();
        writeln!(out, "    ({module:?}, &[{}]),", list.join(", ")).expect("writing to a String");
    }
    // The `mochi` module's own views, in crates/mochi-core/qml/island.
    out.push_str("    (\"mochi\", &[\"DevBubble\", \"HiddenBubbles\", \"Profiler\"]),\n];\n");
    let dest = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets it")).join("qml.rs");
    fs::write(dest, out).expect("writing OUT_DIR/qml.rs");
}
