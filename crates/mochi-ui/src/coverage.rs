//! `mochi-ui --coverage [module]`: how much of each module's QML has a GPUI
//! view. A QML stem counts as a view unless its crate lists it in
//! `COMPONENTS`; each view must be registered under `(module, stem)`.
//! Owned by W0-A.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::collections::BTreeSet;
use std::process::ExitCode;

use mochi_ui_kit::Registry;

use crate::views::CRATES;

include!(concat!(env!("OUT_DIR"), "/qml.rs"));

/// One module's progress.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Module {
    pub(crate) id: String,
    /// QML views with a registered GPUI view.
    pub(crate) ported: Vec<String>,
    /// QML views without one.
    pub(crate) missing: Vec<String>,
    /// QML files listed as components.
    pub(crate) components: Vec<String>,
    /// Registered views with no QML file of that name.
    pub(crate) extra: Vec<String>,
}

pub(crate) fn report(registry: &Registry) -> Vec<Module> {
    let names = registry.names();
    let mut ids: BTreeSet<&str> = QML.iter().map(|(id, _)| *id).collect();
    ids.extend(names.iter().map(|(module, _)| module.as_str()));
    ids.into_iter()
        .map(|id| {
            let stems: &[&str] = QML
                .iter()
                .find(|(module, _)| *module == id)
                .map_or(&[], |(_, stems)| stems);
            let components: &[&str] = CRATES
                .iter()
                .find(|krate| krate.module == id)
                .map_or(&[], |krate| krate.components);
            let registered: BTreeSet<&str> = names
                .iter()
                .filter(|(module, _)| module == id)
                .map(|(_, view)| view.as_str())
                .collect();
            let mut module = Module {
                id: id.to_owned(),
                ..Module::default()
            };
            for stem in stems {
                let list = if components.contains(stem) {
                    &mut module.components
                } else if registered.contains(stem) {
                    &mut module.ported
                } else {
                    &mut module.missing
                };
                list.push((*stem).to_owned());
            }
            module.extra = registered
                .iter()
                .filter(|view| !stems.contains(view))
                .map(|view| (*view).to_owned())
                .collect();
            module
        })
        .collect()
}

pub(crate) fn print(registry: &Registry, only: Option<&str>) -> ExitCode {
    let modules = report(registry);
    if let Some(id) = only
        && !modules.iter().any(|module| module.id == id)
    {
        eprintln!("no module {id}");
        return ExitCode::from(2);
    }
    let (mut ported, mut total) = (0, 0);
    for module in modules
        .iter()
        .filter(|module| only.is_none_or(|id| module.id == id))
    {
        let views = module.ported.len() + module.missing.len();
        ported += module.ported.len();
        total += views;
        println!(
            "{:<16} {:>3}/{:<3} views",
            module.id,
            module.ported.len(),
            views
        );
        if only.is_some() {
            for view in &module.ported {
                println!("  ported     {view}");
            }
            for view in &module.missing {
                println!("  missing    {view}");
            }
            for view in &module.components {
                println!("  component  {view}");
            }
        }
        for view in &module.extra {
            println!("  no QML     {view}");
        }
    }
    println!("{:<16} {ported:>3}/{total:<3} views", "total");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_module_with_qml_is_listed() {
        let modules = report(&crate::registry());
        for id in ["audio", "media", "demo", "mochi", "control-center"] {
            assert!(modules.iter().any(|module| module.id == id), "{id}");
        }
        let media = modules
            .iter()
            .find(|module| module.id == "media")
            .expect("media is listed");
        assert!(
            media
                .missing
                .iter()
                .chain(&media.ported)
                .any(|view| view == "BubbleWide"),
            "{media:?}"
        );
    }

    #[test]
    fn every_view_crate_is_registered() {
        let modules: BTreeSet<&str> = QML.iter().map(|(id, _)| *id).collect();
        let crates: BTreeSet<&str> = CRATES.iter().map(|krate| krate.module).collect();
        assert_eq!(modules, crates);
    }
}
