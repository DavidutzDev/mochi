//! `mochi-ui --coverage [module]`: the views this mochi-ui draws, by module,
//! read from its registry. A build with native plugin views lists those
//! too. With a module id, it lists that module's views by name.
//!
//! It counted QML files against registered views while the views were
//! ported from QML; with the QML gone, the registry is the only list.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::collections::BTreeMap;
use std::process::ExitCode;

use mochi_ui_kit::Registry;

/// The registered views, by module, both sorted.
pub(crate) fn report(registry: &Registry) -> BTreeMap<String, Vec<String>> {
    let mut modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (module, view) in registry.names() {
        modules.entry(module).or_default().push(view);
    }
    modules
}

pub(crate) fn print(registry: &Registry, only: Option<&str>) -> ExitCode {
    let modules = report(registry);
    if let Some(id) = only
        && !modules.contains_key(id)
    {
        eprintln!("no module {id}");
        return ExitCode::from(2);
    }
    let mut total = 0;
    for (id, views) in modules
        .iter()
        .filter(|(id, _)| only.is_none_or(|only| *id == only))
    {
        total += views.len();
        println!("{id:<16} {:>3} views", views.len());
        if only.is_some() {
            for view in views {
                println!("  {view}");
            }
        }
    }
    println!("{:<16} {total:>3} views", "total");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::CRATES;

    #[test]
    fn lists_each_module_with_its_views() {
        let modules = report(&crate::registry());
        for id in ["audio", "media", "demo", "mochi", "control-center"] {
            assert!(modules.contains_key(id), "{id}");
        }
        assert!(modules["media"].iter().any(|view| view == "BubbleWide"));
    }

    #[test]
    fn every_view_crate_registers_views() {
        let modules = report(&crate::registry());
        for krate in CRATES {
            assert!(modules.contains_key(krate.module), "{}", krate.module);
        }
    }
}
